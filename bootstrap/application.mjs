import {execFileSync} from "node:child_process";
import {mkdtempSync, readFileSync, realpathSync, rmSync, writeFileSync} from "node:fs";
import {tmpdir} from "node:os";
import {basename, dirname, join, relative, resolve} from "node:path";
import {fileURLToPath} from "node:url";

const runner = fileURLToPath(import.meta.url);
const stage = dirname(runner);

function run(tool, ...args) {
    return execFileSync(join(stage, tool), args, {stdio: ["ignore", "pipe", "pipe"], maxBuffer: 16777216});
}

export function validateRows(rows, file) {
    const valid = value => typeof value === "string" && value.isWellFormed() && !value.includes("\0");
    if (!Array.isArray(rows)) throw Error(`${file}: expected rows`);
    const keys = new Set();
    for (const {id, title, href} of rows) {
        if (typeof id !== "string" || !/^(0|[1-9]\d{0,19})$/.test(id) || BigInt(id) > 18446744073709551615n)
            throw Error(`${file}: expected an unsigned 64-bit decimal row id`);
        if (keys.has(id)) throw Error(`${file}: duplicate row ${id}`);
        keys.add(id);
        if (!valid(title) || !title.trim() || !valid(href) || !/^https?:\/\//.test(href) || !URL.canParse(href))
            throw Error(`${file}: row ${id} needs a title and an HTTP or HTTPS link`);
    }
    return rows.map(({id, title, href}) => ({id, title, href}));
}

function collection(root, id) {
    const file = join(root, `${id}.json`);
    if (realpathSync(file) !== file) throw Error(`expected a project-local list: ${file}`);
    const {rows, statuses, service, loading, failure} = JSON.parse(readFileSync(file, "utf8"));
    const valid = value => typeof value === "string" && value.isWellFormed() && !value.includes("\0");
    if (!Array.isArray(statuses) || !statuses.length || !statuses.every(valid))
        throw Error(`${file}: expected rows and status strings`);
    if (service === undefined) return {rows: validateRows(rows, file), statuses};
    const {url, maxBytes, maxRows, timeoutMs} = service ?? {};
    if (!valid(url) || !URL.canParse(url) || new URL(url).href !== url ||
        !/^(?:http:\/\/127\.0\.0\.1:\d+|https:\/\/[a-z0-9.-]+(?::\d+)?)\/[a-zA-Z0-9/_-]*$/.test(url) ||
        new URL(url).port === "0") throw Error(`${file}: expected a fixed HTTPS or loopback HTTP service URL`);
    for (const [key, value, limit] of [["maxBytes", maxBytes, 1048576], ["maxRows", maxRows, 1024],
                                      ["timeoutMs", timeoutMs, 60000]]) {
        if (!Number.isInteger(value) || value < 1 || value > limit)
            throw Error(`${file}: expected ${key} between 1 and ${limit}`);
    }
    if (!valid(loading) || !valid(failure)) throw Error(`${file}: expected loading and failure strings`);
    return {rows: [], statuses, loading, failure, service: {url, maxBytes, maxRows, timeoutMs}};
}

export async function fetchRows({url, maxBytes, maxRows, timeoutMs}, query) {
    const controller = new AbortController();
    const timer = setTimeout(() => controller.abort(), timeoutMs);
    try {
        const response = await fetch(`${url}?query=${encodeURIComponent(query)}`, {
            redirect: "error", credentials: "omit", referrerPolicy: "no-referrer",
            cache: "no-store", signal: controller.signal,
        });
        if (!response.ok || !response.body) throw Error(`GET failed: ${response.status}`);
        const reader = response.body.getReader();
        const bytes = new Uint8Array(maxBytes);
        let length = 0;
        for (;;) {
            const {done, value} = await reader.read();
            if (done) break;
            if (value.length > maxBytes - length) throw Error("response exceeds maxBytes");
            bytes.set(value, length);
            length += value.length;
        }
        const {rows} = JSON.parse(new TextDecoder("utf-8", {fatal: true}).decode(bytes.subarray(0, length)));
        if (rows?.length > maxRows) throw Error("response exceeds maxRows");
        return validateRows(rows, url);
    } finally {
        clearTimeout(timer);
        controller.abort();
    }
}

function bindings(functions, bodies, file, source, root) {
    const spans = new Map(bodies.trim().split("\n").map(line => {
        const [name, start, end] = line.split(" ");
        return [name, `${file}: bytes ${start}..${end}: ${source.subarray(+start, +end)}`];
    }));
    function expect(name, inputs, outputs) {
        if (!Object.hasOwn(functions, name)) throw Error(`${file}: missing function ${name}`);
        const {parameters, returns} = functions[name];
        if (parameters.length !== inputs.length || parameters.some(([, type], i) => type !== inputs[i])
            || !outputs.includes(returns)) {
            throw Error(`${spans.get(name)}: expected ${name}(${inputs.join(", ")}) -> ${outputs.join(" or ")}`);
        }
        return returns;
    }
    const scalars = ["bool", "u8", "u16", "u64"];
    const state = expect("initial", [], scalars);
    const message = functions.update?.parameters[1]?.[1];
    if (!scalars.includes(message)) throw Error(`${spans.get("update") ?? file}: expected update(state, message) with a scalar message`);
    expect("update", [state, message], [state]);
    const effect = Object.hasOwn(functions, "effect");
    if (effect) expect("effect", [state, message], [`Option<${message}>`]);
    const controls = [];
    for (const fn of Object.keys(functions)) {
        const match = /^(text|button|field|submit|list)_(.+)$/.exec(fn);
        if (!match) continue;
        const [, role, id] = match;
        const inputs = role === "list" ? [state, "u64", "bool"] : role === "submit" ? [state, "bool"] : [state];
        const type = expect(fn, inputs, role === "text" ? scalars :
            role === "button" || role === "submit" ? [message] : ["bool"]);
        if (controls.some(control => control.id === id)) throw Error(`${spans.get(fn)}: duplicate control ${id}`);
        const name = id[0].toUpperCase() + id.slice(1).replaceAll("_", " ");
        const control = {role, id, name, fn, type};
        if (role === "list") {
            control.status = `status_${id}`;
            expect(control.status, [state, "u64"], ["u8"]);
            Object.assign(control, collection(root, id));
        }
        controls.push(control);
    }
    if (controls.some(c => ["field", "submit", "list"].includes(c.role)) &&
        ["field", "submit"].some(role => controls.filter(c => c.role === role).length !== 1))
        throw Error(`${file}: expected one field_ and one submit_ control`);
    if (!controls.length) throw Error(`${file}: expected text_ or button_ view functions`);
    const service = controls.find(c => c.service)?.service;
    if (service && controls.filter(c => c.role === "list").length !== 1)
        throw Error(`${file}: a live service requires one list`);
    return {state, message, effect, controls, service};
}

export function compileApplication(project, targets = ["native"]) {
    const root = realpathSync(project);
    const tmp = mkdtempSync(join(tmpdir(), "gilt-"));
    try {
        const manifest = readFileSync(join(root, "gilt.json"));
        const {application} = JSON.parse(manifest);
        if (typeof application !== "string") throw Error("expected an application entry in gilt.json");
        if (application.endsWith(".proof")) throw Error(`rename ${application} to use .gilt`);
        const file = resolve(root, application);
        if (!application.endsWith(".gilt") || relative(root, file) !== application || realpathSync(file) !== file)
            throw Error("expected a project-relative .gilt application path");
        const save = (name, data) => {
            const path = join(tmp, name);
            writeFileSync(path, data);
            return path;
        };
        const decoded = run("baseline", save("gilt.json", manifest), "decode", "manifest");
        const sources = run("baseline", save("decoded", decoded), "manifest").toString().trim().split("\n");
        if (!sources.some(path => {
            const child = relative(resolve(root, path), file);
            return child !== ".." && !child.startsWith("../");
        }))
            throw Error(`${application} is outside the project sources`);
        const source = readFileSync(file);
        function scan(bytes) {
            const input = save("source.gilt", bytes);
            const events = save("events", run("scan", input, "0", "0"));
            const tokens = save("tokens", run("project", "tokens", input, events));
            return {events, tokens};
        }
        let {events, tokens} = scan(source);
        const pure = mode => run("pure", tokens, events, mode, "0", process.env.GILT_TOKEN_BYTES || "0").toString();
        let code;
        try {
            code = pure("module");
        } catch {
            let trace;
            try { trace = pure("diagnose-js"); } catch (error) { trace = error.stdout.toString(); }
            const diagnostic = trace.trim().split("\n").at(-1);
            if (!/^\d+ \d+ /.test(diagnostic)) throw Error(`${file}: ${diagnostic || "invalid application source"}`);
            const [start, end, ...reason] = diagnostic.split(" ");
            throw Error(`${file}: bytes ${start}..${end}: ${reason.join(" ")}: ${source.subarray(+start, +end)}`);
        }
        const {functions} = JSON.parse(pure("contracts"));
        const model = bindings(functions, pure("bodies"), file, source, root);
        if (model.service) {
            const policy = readFileSync(join(root, "search.gilt"));
            const baseline = readFileSync(join(root, "search.contracts.json"));
            run("gilt-driver", "prove", save("search.gilt", policy), "--baseline",
                save("search.contracts.json", baseline));
            ({events, tokens} = scan(Buffer.concat([source, Buffer.from("\n"), policy])));
            code = pure("module");
        }
        const module = readFileSync(join(stage, "scalar.mjs"), "utf8") + "\n" + code;
        const native = targets.includes("native") ? pure("application-c") : undefined;
        return {model, module, source, native, title: basename(root)};
    } finally {
        rmSync(tmp, {recursive: true, force: true});
    }
}

export function mount(model, api, commit, transport = fetchRows) {
    let state;
    let submitted = "";
    let epoch = 0n, active = false, failed = false, requested = "", accepted;
    let actions;
    const queue = [];
    let draining = false;
    function update(message) {
        return {
            next: api.update(state, message),
            completion: model.effect ? api.effect(state, message) : null,
        };
    }
    function render(next) {
        const handlers = new Map();
        const view = model.controls.map(({id, name, role, fn, rows, statuses, status, loading, failure}) => {
            if (role === "list") {
                const visible = (accepted ?? rows).filter(row =>
                    api[fn](next, BigInt(row.id), !!accepted || row.title.includes(submitted)));
                const template = statuses[api[status](next, BigInt(visible.length))];
                if (template === undefined) throw Error(`unknown status for ${id}`);
                let label = template.replaceAll("{query}", () => submitted);
                if (active || failed) label = (active ? loading : failure).replaceAll("{query}", () => requested)
                    + (accepted ? ` ${label}` : "");
                return {id, role, name, rows: visible, status: label, ...(failed && {failed})};
            }
            if (role === "field") return {id, role, name, required: api[fn](next), value: submitted};
            if (role === "submit") {
                handlers.set(id, value => api[fn](next, value === ""));
                return {id, role, name};
            }
            const value = api[fn](next);
            if (role === "text") return {id, role, text: String(value)};
            handlers.set(id, value);
            return {id, role, name};
        });
        state = next;
        actions = handlers;
        commit({state, view});
    }
    render(api.initial());
    function activate(id, value) {
        if (!actions.has(id)) throw Error(`unknown button ${id}`);
        const action = actions.get(id);
        if (typeof action === "function") {
            if (typeof value !== "string" || !value.isWellFormed() || /[\r\n\0]/.test(value))
                throw Error("expected single-line text");
            if (model.service) {
                if (!api.issue_search(epoch)) return;
                active = api.start_active(epoch, active);
                const ticket = epoch = api.start_epoch(epoch);
                requested = value;
                failed = false;
                render(state);
                function finish(rows) {
                    const publish = api.publish(epoch, active, ticket);
                    active = api.keep_active(epoch, active, ticket);
                    if (!publish) return;
                    if (!rows) {
                        failed = true;
                        render(state);
                        return;
                    }
                    accepted = rows;
                    dispatch({message: action(value), value});
                }
                return transport(model.service, value).then(finish, () => finish(null));
            }
            dispatch({message: action(value), value});
        } else dispatch({message: action});
    }
    function dispatch(event) {
        queue.push(event);
        if (draining) return;
        draining = true;
        try {
            for (let i = 0; i < queue.length; i++) {
                if (i === 65536) throw Error("application exceeded 65536 messages in one activation");
                const {message, value} = queue[i];
                const {next, completion} = update(message);
                if (value !== undefined) submitted = value;
                render(next);
                if (completion?.[0] === 1) queue.push({message: completion[1]});
            }
        } finally {
            queue.length = 0;
            draining = false;
        }
    }
    return activate;
}

if (process.argv[1] === runner) {
    try {
        const [, , project, ...buttons] = process.argv;
        if (!project) throw Error("usage: gilt replay PROJECT [BUTTON ...]");
        const {model, module} = compileApplication(project, []);
        const api = await import(`data:text/javascript;base64,${Buffer.from(module).toString("base64")}`);
        const activate = mount(model, api, frame => console.log(JSON.stringify(frame,
            (_, value) => typeof value === "bigint" ? String(value) : value)));
        const field = model.controls.find(c => c.role === "field");
        for (const button of buttons) {
            if (field && button.startsWith(`${field.id}=`))
                await activate(model.controls.find(c => c.role === "submit").id, button.slice(field.id.length + 1));
            else activate(button);
        }
    } catch (error) {
        console.error(`gilt: ${error.message}`);
        process.exitCode = 2;
    }
}
