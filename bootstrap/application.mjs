import {execFileSync} from "node:child_process";
import {createHash} from "node:crypto";
import {accessSync, constants, lstatSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, realpathSync, renameSync, rmSync, writeFileSync} from "node:fs";
import {tmpdir} from "node:os";
import {basename, dirname, join, relative, resolve} from "node:path";
import {fileURLToPath} from "node:url";
import {mount, valid, validateRows} from "./application-runtime.mjs";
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

function collection(root, id, inputs) {
    const file = join(root, `${id}.json`);
    if (realpathSync(file) !== file) throw Error(`expected a project-local list: ${file}`);
    const bytes = readFileSync(file);
    inputs[`${id}.json`] = sha256(bytes);
    const {rows, statuses, compact, preferences, service, loading, failure} = JSON.parse(bytes);
    if (preferences !== undefined && (compact === undefined || typeof preferences !== "string"
        || !/^[a-z][a-z0-9_-]{0,62}$/.test(preferences)))
        throw Error(`${file}: preferences needs an app identifier and a compact switch`);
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

function bindings(functions, bodies, file, source, root, targets, inputs) {
    const spans = new Map(bodies.trim().split("\n").map(line => {
        const [name, start, end] = line.split(" ");
        return [name, [+start, +end]];
    }));
    function invalid(name, message) {
        const [start, end] = spans.get(name) ?? [source.length, source.length];
        throw diagnostic(file, source, start, end, message);
    }
    function expect(name, inputs, outputs, owner) {
        if (!Object.hasOwn(functions, name)) invalid(owner, `missing function ${name}`);
        const {parameters, returns} = functions[name];
        if (parameters.length !== inputs.length || parameters.some(([, type], i) => type !== inputs[i])
            || !outputs.includes(returns)) {
            invalid(name, `expected ${name}(${inputs.join(", ")}) -> ${outputs.join(" or ")}`);
        }
        return returns;
    }
    const scalars = ["bool", "u8", "u16", "u64"];
    const state = expect("initial", [], scalars);
    if (!Object.hasOwn(functions, "update")) invalid("update", "missing function update");
    const message = functions.update?.parameters[1]?.[1];
    if (!scalars.includes(message)) invalid("update", "expected update(state, message) with a scalar message");
    expect("update", [state, message], [state]);
    const effect = Object.hasOwn(functions, "effect");
    if (effect) expect("effect", [state, message], [`Option<${message}>`]);
    if (targets.includes("server")) expect("http_status", ["bool", "bool", "bool"], ["u16"]);
    const controls = [];
    const signatures = {
        text: [[state], scalars], button: [[state], [message]], switch: [[state], [message]],
        notice: [[state], ["bool"]], field: [[state], ["bool"]], submit: [[state, "bool"], [message]],
        list: [[state, "u64", "bool"], ["bool"]], row: [[state], ["u8"]],
        column: [[state], ["u8"]], progress: [[state], ["u8"]],
    };
    for (const fn of Object.keys(functions)) {
        const match = /^([^_]+)_(.+)$/.exec(fn);
        if (!match || !Object.hasOwn(signatures, match[1])) continue;
        const [, role, id] = match;
        const type = expect(fn, ...signatures[role]);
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
            if (control[prop]) expect(control[prop], [state], [prop === "max" ? "u8" : "bool"], fn);
        }
        if (role === "list") {
            control.status = `status_${id}`;
            expect(control.status, [state, "u64"], ["u8"], fn);
            Object.assign(control, collection(root, id, inputs));
        }
        controls.push(control);
    }
    if (!controls.length) invalid(undefined, "expected application view functions");
    const search = controls.find(c => ["field", "submit", "list"].includes(c.role));
    if (search && ["field", "submit"].some(role => controls.filter(c => c.role === role).length !== 1))
        invalid(search.fn, "expected one field_ and one submit_ control");
    const live = controls.find(c => c.service);
    const service = live?.service;
    if (service && controls.filter(c => c.role === "list").length !== 1)
        invalid(live.fn, "a live service requires one list");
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
    const field = controls.findIndex(c => c.role === "field");
    const button = controls.find(c => c.role === "submit");
    const submit = button?.id;
    if (targets.includes("server") && button && controls[field].parent !== button.parent)
        invalid(button.fn, "server form field and submit button must share a parent");
    const request = button && Object.hasOwn(functions, `request_${submit}`) ? `request_${submit}` : undefined;
    if (request) expect(request, [state, message, "bool"], ["bool"]);
    return {state, message, effect, controls, preference, service, field, submit, request, messageLimit: 65536};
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
                /^(application.*\.mjs|scalar\.(h|mjs|smt2)|http\.c|runtime\.c|json\.js|scan|project|projects|pure|driver|baseline|report|response|samples)$/.test(name))
                .map(name => [name, sha256(readFileSync(join(stage, name)))])),
            sha256: sha256(readFileSync(join(stage, "gilt-driver")))},
        source: application, source_sha256: sha256(source),
        source_proof: {status: proof.status, baseline_sha256: inputs[contracts]},
        search_proof: compiled.searchProof,
        targets: targets.map(target => {
            const {service, storage} = hosts.get(target);
            const required_services = [service];
            const limits = {messages_per_activation: compiled.model.messageLimit, http};
            if (compiled.model.preference && storage) {
                required_services.push(storage);
                limits.preference_bytes = 1;
            }
            if (http && target === "native") {
                required_services.push("std.v1.http", "libcurl", "json-glib", "std.v1.clock", "GTask");
                limits.header_bytes = 65536;
            } else if (http) required_services.push("fetch", "jsonDecoder", "performance.now", "AbortController", "setTimeout");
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
    const field = model.controls[model.field];
    for (const button of buttons) {
        if (field && button.startsWith(`${field.id}=`))
            await activate(model.submit, button.slice(field.id.length + 1));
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
