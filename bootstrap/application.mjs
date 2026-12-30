import {execFileSync} from "node:child_process";
import {createHash} from "node:crypto";
import {accessSync, constants, lstatSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, realpathSync, renameSync, rmSync, writeFileSync} from "node:fs";
import {tmpdir} from "node:os";
import {basename, dirname, join, relative, resolve} from "node:path";
import {fileURLToPath} from "node:url";
import {buildNative} from "./application-native.mjs";
import {buildServer, buildWeb} from "./application-web.mjs";

const runner = fileURLToPath(import.meta.url);
const stage = dirname(runner);
const sha256 = bytes => createHash("sha256").update(bytes).digest("hex");

function run(tool, ...args) {
    return execFileSync(join(stage, tool), args, {stdio: ["ignore", "pipe", "pipe"], maxBuffer: 16777216});
}

function verify(args, root, tmp) {
    try {
        return JSON.parse(run("gilt-driver", ...args, "--json"));
    } catch (error) {
        if (!error.stdout?.length) throw error;
        const report = JSON.parse(error.stdout, (key, value) =>
            tmp && typeof value === "string" && value.startsWith(tmp + "/") ? root + value.slice(tmp.length) : value);
        const diagnostics = report.diagnostics ?? report.results.flatMap(({id, diagnostic, detail, code}) => {
            if (!diagnostic) return detail ? [{code, message: detail}] : [];
            const file = join(root, id);
            const {start, end} = diagnostic;
            const expression = start != null ? readFileSync(file).subarray(start, end).toString() : undefined;
            return [{file, expression, ...diagnostic}];
        });
        const message = diagnostics.map(({source, file, start, end, expression, message, counterexample}) =>
            [source ?? file, start != null && `bytes ${start}..${end}`, expression, message,
             Object.entries(counterexample ?? {}).map(([k, v]) => `${k}=${v}`).join(", ")].filter(Boolean).join(": ")
        ).join("\n");
        throw Object.assign(Error(message || report.status), {report: {...report, diagnostics, exit: error.status}});
    }
}

function diagnostic(file, source, start, end, message, code = "application") {
    const expression = source.subarray(start, end).toString();
    return Object.assign(Error(`${file}: bytes ${start}..${end}: ${expression}: ${message}`),
        {diagnostic: {file, start, end, code, message, expression}});
}

function checkServices(file, source, input, targets) {
    if (!source.includes("import")) return;
    const events = run("scan", input, "0", "2");
    const tokens = [];
    for (const [, first, last] of events.toString().matchAll(/^(\d+)\n(\d+)\n\d+\n/gm)) {
        const text = source.subarray(+first, +last).toString();
        if (!text.startsWith("//")) tokens.push({text, start: +first, end: +last});
    }
    for (let i = 0; i < tokens.length; i++) {
        if (tokens[i].text !== "import" || tokens[i + 1]?.text !== "std") continue;
        if (tokens[i + 2]?.text !== "." || tokens[i + 3]?.text !== "v1"
            || tokens[i + 4]?.text !== "." || !tokens[i + 5]) continue;
        const service = tokens[i + 5].text;
        const target = targets.includes("web") ? "web" : targets[0] ?? "replay";
        const call = tokens.findIndex((token, j) => token.text === service
            && tokens[j + 1]?.text === "." && tokens[j + 3]?.text === "(");
        const start = tokens[call]?.start ?? tokens[i + 1].start;
        const end = tokens[call < 0 ? i + 5 : call + 2].end;
        throw diagnostic(file, source, start, end,
            `${target} applications do not support std.v1.${service}`, "runtime-target");
    }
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

function collection(root, id, inputs) {
    const file = join(root, `${id}.json`);
    if (realpathSync(file) !== file) throw Error(`expected a project-local list: ${file}`);
    const bytes = readFileSync(file);
    inputs[`${id}.json`] = sha256(bytes);
    const {rows, statuses, compact, preferences, service, loading, failure} = JSON.parse(bytes);
    if (preferences !== undefined && (compact === undefined || typeof preferences !== "string"
        || !/^[a-z][a-z0-9_-]{0,62}$/.test(preferences)))
        throw Error(`${file}: preferences needs an app identifier and a compact switch`);
    const valid = value => typeof value === "string" && value.isWellFormed() && !value.includes("\0");
    if (!Array.isArray(statuses) || !statuses.length || !statuses.every(valid))
        throw Error(`${file}: expected rows and status strings`);
    if (service === undefined) return {rows: validateRows(rows, file), statuses, compact, preferences};
    const {url, maxBytes, maxRows, timeoutMs} = service ?? {};
    if (!valid(url) || !URL.canParse(url) || new URL(url).href !== url ||
        !/^(?:http:\/\/127\.0\.0\.1:\d+|https:\/\/[a-z0-9.-]+(?::\d+)?)\/[a-zA-Z0-9/_-]*$/.test(url) ||
        new URL(url).port === "0") throw Error(`${file}: service.url=${JSON.stringify(url)}: expected a fixed HTTPS or loopback HTTP service URL`);
    for (const [key, value, limit] of [["maxBytes", maxBytes, 1048576], ["maxRows", maxRows, 1024],
                                      ["timeoutMs", timeoutMs, 60000]]) {
        if (!Number.isInteger(value) || value < 1 || value > limit)
            throw Error(`${file}: service.${key}=${JSON.stringify(value)}: expected ${key} between 1 and ${limit}`);
    }
    if (!valid(loading) || !valid(failure)) throw Error(`${file}: expected loading and failure strings`);
    return {rows: [], statuses, compact, preferences, loading, failure, service: {url, maxBytes, maxRows, timeoutMs}};
}

export async function fetchRows({url, maxBytes, maxRows, timeoutMs}, query, signal) {
    const controller = new AbortController();
    const timer = setTimeout(() => controller.abort(), timeoutMs);
    const stop = () => {
        clearTimeout(timer);
        controller.abort();
    };
    signal?.addEventListener("abort", stop, {once: true});
    try {
        signal?.throwIfAborted();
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
        signal?.removeEventListener("abort", stop);
        stop();
    }
}

function bindings(functions, bodies, file, source, root, targets, inputs) {
    const spans = new Map(bodies.trim().split("\n").map(line => {
        const [name, start, end] = line.split(" ");
        return [name, [+start, +end]];
    }));
    function invalid(name, message) {
        if (!spans.has(name)) throw Error(`${file}: ${message}`);
        throw diagnostic(file, source, ...spans.get(name), message);
    }
    function expect(name, inputs, outputs) {
        if (!Object.hasOwn(functions, name)) throw Error(`${file}: missing function ${name}`);
        const {parameters, returns} = functions[name];
        if (parameters.length !== inputs.length || parameters.some(([, type], i) => type !== inputs[i])
            || !outputs.includes(returns)) {
            invalid(name, `expected ${name}(${inputs.join(", ")}) -> ${outputs.join(" or ")}`);
        }
        return returns;
    }
    const scalars = ["bool", "u8", "u16", "u64"];
    const state = expect("initial", [], scalars);
    const message = functions.update?.parameters[1]?.[1];
    if (!scalars.includes(message)) invalid("update", "expected update(state, message) with a scalar message");
    expect("update", [state, message], [state]);
    const effect = Object.hasOwn(functions, "effect");
    if (effect) expect("effect", [state, message], [`Option<${message}>`]);
    if (targets.includes("server")) expect("http_status", ["bool", "bool", "bool"], ["u16"]);
    const controls = [];
    const output = {text: scalars, button: [message], switch: [message], notice: ["bool"],
        field: ["bool"], submit: [message], list: ["bool"]};
    for (const fn of Object.keys(functions)) {
        const match = /^(text|button|switch|progress|row|column|notice|field|submit|list)_(.+)$/.exec(fn);
        if (!match) continue;
        const [, role, id] = match;
        const parameters = role === "list" ? [state, "u64", "bool"] : role === "submit" ? [state, "bool"] : [state];
        const type = expect(fn, parameters, output[role] ?? ["u8"]);
        if (controls.some(control => control.id === id)) invalid(fn, `duplicate control ${id}`);
        const parts = id.split("__");
        const leaf = parts.pop();
        const parent = parts.join("__");
        if (!leaf || (parts.length && !controls.some(c => c.id === parent && ["row", "column"].includes(c.role))))
            invalid(fn, `expected a preceding row or column for ${id}`);
        const name = leaf[0].toUpperCase() + leaf.slice(1).replaceAll("_", " ");
        const control = {role, id, name, fn, type, parent};
        if (role === "switch") control.checked = `checked_${id}`;
        if (role === "progress") control.max = `maximum_${id}`;
        if (role === "button" && Object.hasOwn(functions, `enabled_${id}`)) control.enabled = `enabled_${id}`;
        if (Object.hasOwn(functions, `emphasis_${id}`)) control.emphasis = `emphasis_${id}`;
        for (const prop of ["enabled", "checked", "max", "emphasis"]) {
            if (control[prop]) expect(control[prop], [state], [prop === "max" ? "u8" : "bool"]);
        }
        if (role === "list") {
            control.status = `status_${id}`;
            expect(control.status, [state, "u64"], ["u8"]);
            Object.assign(control, collection(root, id, inputs));
        }
        controls.push(control);
    }
    if (!controls.length) throw Error(`${file}: expected application view functions`);
    if (controls.some(c => ["field", "submit", "list"].includes(c.role)) &&
        ["field", "submit"].some(role => controls.filter(c => c.role === role).length !== 1))
        throw Error(`${file}: expected one field_ and one submit_ control`);
    const service = controls.find(c => c.service)?.service;
    if (service && controls.filter(c => c.role === "list").length !== 1)
        throw Error(`${file}: a live service requires one list`);
    let preference;
    for (const list of controls.filter(c => c.compact !== undefined)) {
        const toggle = controls.find(c => c.role === "switch" && c.id === list.compact);
        if (!toggle) invalid(list.fn, `expected a switch for compact rows in ${list.id}.json`);
        if (list.preferences) {
            if (preference) invalid(list.fn, "expected only one compact preference per application");
            preference = {app: list.preferences, ...toggle};
        }
        list.compact = toggle.checked;
    }
    return {state, message, effect, controls, preference, service};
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
        const inputs = {"gilt.json": sha256(manifest), [application]: sha256(source)};
        function scan(bytes) {
            const input = save("source.gilt", bytes);
            const events = save("events", run("scan", input, "0", "0"));
            const tokens = save("tokens", run("project", "tokens", input, events));
            return {events, tokens};
        }
        checkServices(file, source, file, targets);
        let {events, tokens} = scan(source);
        const pure = mode => run("pure", tokens, events, mode, "0", process.env.GILT_TOKEN_BYTES || "0").toString();
        function generate(mode, policy) {
            try { return pure(mode); } catch {}
            let trace;
            try { trace = pure("diagnose-js"); } catch (error) { trace = error.stdout.toString(); }
            const detail = trace.trim().split("\n").at(-1);
            if (!/^\d+ \d+ /.test(detail)) throw Error(`${file}: ${detail || "invalid application source"}`);
            const [start, end, ...reason] = detail.split(" ");
            const base = source.length + 1;
            if (policy && +start >= base)
                throw diagnostic(join(root, "search.gilt"), policy, start - base, end - base, reason.join(" "));
            throw diagnostic(file, source, +start, +end, reason.join(" "));
        }
        let code = generate("module");
        const {functions} = JSON.parse(pure("contracts"));
        const model = bindings(functions, pure("bodies"), file, source, root, targets, inputs);
        let searchProof, policy;
        if (model.service) {
            const path = join(root, "search.gilt");
            policy = readFileSync(path);
            checkServices(path, policy, path, targets);
            const baseline = readFileSync(join(root, "search.contracts.json"));
            inputs["search.gilt"] = sha256(policy);
            inputs["search.contracts.json"] = sha256(baseline);
            if (sha256(baseline) !== "1a76b4632941f694da3042ec0fafa9192a0898e12f9ff8ad9ba584006d2e36e1")
                throw Error(`${root}/search.contracts.json: restore the reviewed search contract from the catalog starter`);
            verify(["prove", save("search.gilt", policy), "--baseline",
                save("search.contracts.json", baseline)], root, tmp);
            searchProof = {status: "passed", source: "search.gilt", source_sha256: sha256(policy),
                baseline_sha256: sha256(baseline)};
            ({events, tokens} = scan(Buffer.concat([source, Buffer.from("\n"), policy])));
            code = generate("module", policy);
        }
        const module = readFileSync(join(stage, "scalar.mjs"), "utf8") + "\n" + code;
        const native = targets.includes("native") ? generate("application-c", policy) : undefined;
        return {model, module, source, native, title: basename(root), application, manifest, searchProof, inputs};
    } finally {
        rmSync(tmp, {recursive: true, force: true});
    }
}

export function mount(model, api, commit, transport = fetchRows, snapshot) {
    let state;
    let submitted = "";
    let epoch = 0n, active = false, failed = false, requested = "", accepted;
    let actions, pending, disposed = false;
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
        const view = model.controls.map(({id, name, role, fn, checked, max, enabled, emphasis,
                                          rows, statuses, status, compact, loading, failure}) => {
            if (role === "list") {
                const visible = (accepted ?? rows).filter(row =>
                    api[fn](next, BigInt(row.id), !!accepted || row.title.includes(submitted)));
                const template = statuses[api[status](next, BigInt(visible.length))];
                if (template === undefined) throw Error(`unknown status for ${id}`);
                let label = template.replaceAll("{query}", () => submitted);
                if (active || failed) label = (active ? loading : failure).replaceAll("{query}", () => requested)
                    + (accepted ? ` ${label}` : "");
                return {id, role, name, rows: visible, compact: compact && api[compact](next),
                    status: label, ...(active && {loading: true}), ...(failed && {failed})};
            }
            if (role === "field") return {id, role, name, required: api[fn](next), value: submitted};
            if (role === "submit") {
                handlers.set(id, value => api[fn](next, value === ""));
                return {id, role, name};
            }
            const value = api[fn](next);
            const node = {id, role};
            if (emphasis) node.emphasis = api[emphasis](next);
            if (role === "text") return {...node, text: String(value)};
            if (role === "row" || role === "column") return {...node, gap: value};
            if (role === "notice") return {...node, name, visible: value};
            if (role === "progress") {
                const limit = api[max](next);
                if (!limit || value > limit) throw Error(`invalid progress ${id}: ${value}/${limit}`);
                return {...node, name, value, max: limit};
            }
            if (checked) node.checked = api[checked](next);
            if (enabled) node.enabled = api[enabled](next);
            handlers.set(id, {message: value, enabled: node.enabled !== false});
            return {...node, name};
        });
        state = next;
        actions = handlers;
        if (!snapshot) commit({state, view});
    }
    render(api.initial());
    function activate(id, value) {
        if (disposed) return;
        if (!actions.has(id)) throw Error(`unknown button ${id}`);
        const action = actions.get(id);
        if (typeof action === "function") {
            if (typeof value !== "string" || !value.isWellFormed() || /[\r\n\0]/.test(value))
                throw Error("expected single-line text");
            if (model.service) {
                if (!api.issue_search(epoch)) return;
                pending?.abort();
                const request = pending = new AbortController();
                active = api.start_active(epoch, active);
                const ticket = epoch = api.start_epoch(epoch);
                requested = value;
                failed = false;
                render(state);
                function finish(rows) {
                    if (disposed) return;
                    const publish = api.publish(epoch, active, ticket);
                    active = api.keep_active(epoch, active, ticket);
                    if (!publish) return;
                    pending = undefined;
                    if (!rows) {
                        failed = true;
                        render(state);
                        return;
                    }
                    accepted = rows;
                    dispatch({message: action(value), value});
                }
                if (snapshot) return finish(snapshot.rows);
                return transport(model.service, value, request.signal).then(finish, () => finish(null));
            }
            dispatch({message: action(value), value});
        } else if (action.enabled) dispatch(action);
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
    activate.retry = () => {
        if (failed) return activate(model.controls.find(control => control.role === "submit").id, requested);
    };
    activate.cancel = () => {
        if (!active) return;
        active = api.cancel_active(active);
        pending.abort();
        pending = undefined;
        if (!disposed) render(state);
    };
    activate.dispose = () => {
        disposed = true;
        activate.cancel();
        failed = false;
        actions.clear();
    };
    if (snapshot) {
        if (snapshot.query !== null)
            activate(model.controls.find(control => control.role === "submit").id, snapshot.query);
        snapshot = undefined;
        render(state);
    }
    return activate;
}

function init(project, args) {
    const starters = JSON.parse(readFileSync(join(stage, "application-starters.json"), "utf8"));
    const name = args[1];
    if (project.startsWith("-") || args.length !== 2 || !Object.hasOwn(starters, name))
        throw Error("usage: gilt init DIR --app counter|checklist|catalog");
    mkdirSync(project);
    try {
        mkdirSync(join(project, "src"));
        for (const [file, contents] of Object.entries(starters[name]))
            writeFileSync(join(project, file), contents, {flag: "wx"});
    } catch (error) {
        rmSync(project, {recursive: true, force: true});
        throw error;
    }
}

function build(project, args) {
    const hosts = new Map([
        ["native", {emit: buildNative, service: "gtk4", storage: "preference_file"}],
        ["web", {emit: buildWeb, service: "dom", storage: "localStorage"}],
        ["server", {emit: buildServer, service: "node:http"}],
    ]);
    const targets = [];
    let output;
    for (let i = 0; i < args.length; i++) {
        if (args[i] === "--json") continue;
        if (args[i] === "--target") {
            const name = args[++i];
            if (!hosts.has(name)) throw Error(`unsupported application target: ${name}`);
            if (!targets.includes(name)) targets.push(name);
        } else if (args[i] === "--out" && !output) {
            output = args[++i];
        } else throw Error(`unexpected application build option: ${args[i]}`);
    }
    if (!targets.length || !output || output.startsWith("-"))
        throw Error("usage: gilt build PROJECT --target native|web|server [--target ...] --out NEW_DIRECTORY [--json]");
    const root = realpathSync(project);
    const compiled = compileApplication(root, targets);
    const {application, source, manifest} = compiled;
    const {inputs} = compiled;
    const contracts = JSON.parse(manifest).verify?.contracts;
    if (contracts) inputs[contracts] = sha256(readFileSync(join(root, contracts)));
    const verification = verify(["verify", root], root);
    for (const {phase, id} of verification.results)
        if (phase === "proof") inputs[id] ??= sha256(readFileSync(join(root, id)));
    const proof = verification.results.find(row => row.phase === "proof" && row.id === application);
    if (proof?.status !== "passed") throw Error(`incomplete source proof for ${application}`);
    if (Object.entries(inputs).some(([path, hash]) => sha256(readFileSync(join(root, path))) !== hash))
        throw Error("application changed during verification");
    const http = compiled.model.service;
    const report = {
        inputs, title: compiled.title,
        compiler: {version: run("gilt-driver", "--version").toString().trim(),
            components: Object.fromEntries(readdirSync(stage).filter(name =>
                /^(application.*\.mjs|scalar\.(h|mjs|smt2)|http\.c|scan|project|projects|pure|driver|baseline|report|response|samples)$/.test(name))
                .map(name => [name, sha256(readFileSync(join(stage, name)))])),
            sha256: sha256(readFileSync(join(stage, "gilt-driver")))},
        source: application, source_sha256: sha256(source),
        source_proof: {status: proof.status, baseline_sha256: inputs[contracts]},
        search_proof: compiled.searchProof,
        targets: targets.map(target => {
            const {service, storage} = hosts.get(target);
            const required_services = [service];
            const limits = {messages_per_activation: 65536, http};
            if (compiled.model.preference && storage) {
                required_services.push(storage);
                limits.preference_bytes = 1;
            }
            if (http) required_services.push("std.v1.http", "json", "std.v1.clock");
            return {target, required_services, limits};
        }),
    };
    const destination = resolve(output);
    if (lstatSync(destination, {throwIfNoEntry: false})) throw Error(`output already exists: ${output}`);
    const tmp = mkdtempSync(join(dirname(destination), ".gilt-"));
    try {
        for (const target of targets) {
            const directory = targets.length === 1 ? tmp : join(tmp, target);
            if (directory !== tmp) mkdirSync(directory);
            hosts.get(target).emit(compiled, directory);
            if (target === "native") accessSync(join(directory, "program"), constants.X_OK);
        }
        writeFileSync(join(tmp, "build.json"), JSON.stringify(report, null, 2) + "\n");
        renameSync(tmp, destination);
    } catch (error) {
        rmSync(tmp, {recursive: true, force: true});
        throw error;
    }
    if (args.includes("--json")) console.log(JSON.stringify(report));
}

async function replay(project, buttons) {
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
}

function editorBindings(request, buffer, events, tokens) {
    const {uri} = JSON.parse(readFileSync(request)).params.textDocument;
    if (!uri.startsWith("file:")) return;
    const file = fileURLToPath(uri);
    let root = dirname(file);
    while (!lstatSync(join(root, "gilt.json"), {throwIfNoEntry: false})) {
        if (dirname(root) === root) return;
        root = dirname(root);
    }
    const {application} = JSON.parse(readFileSync(join(root, "gilt.json")));
    if (application !== relative(root, file)) return;
    const tmp = mkdtempSync(join(tmpdir(), "gilt-editor-"));
    try {
        const source = readFileSync(buffer);
        const input = join(tmp, "source.gilt");
        writeFileSync(input, source);
        checkServices(file, source, input, []);
        for (const [name, path] of [["events", events], ["tokens", tokens]])
            writeFileSync(join(tmp, name), readFileSync(path));
        const pure = mode => run("pure", join(tmp, "tokens"), join(tmp, "events"), mode, "0", "0").toString();
        bindings(JSON.parse(pure("contracts")).functions, pure("bodies"), file, source, root, [], {});
    } finally {
        rmSync(tmp, {recursive: true, force: true});
    }
}

if (process.argv[1] === runner) {
    const [, , command, project, ...args] = process.argv;
    try {
        if (command === "bindings") editorBindings(project, ...args);
        else if (command === "init") init(project, args);
        else if (command === "build") build(project, args);
        else await replay(project, args);
    } catch (error) {
        if (command === "bindings") {
            if (error.diagnostic) {
                const {start, end, message} = error.diagnostic;
                console.log(`${start} ${end} ${message}`);
                process.exitCode = 1;
            }
        } else if (command === "build" && args.includes("--json")) {
            const issue = error.diagnostic ?? {code: "application", message: error.message};
            console.log(JSON.stringify(error.report ?? {status: "failed", exit: 2, diagnostics: [issue]}));
        } else console.error(`gilt: ${error.message}`);
        if (command !== "bindings") process.exitCode = error.report?.exit ?? 2;
    }
}
