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

function bindings(functions, bodies, file, source) {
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
    const output = {text: scalars, button: [message], switch: [message], notice: ["bool"]};
    for (const fn of Object.keys(functions)) {
        const match = /^(text|button|switch|progress|row|column|notice)_(.+)$/.exec(fn);
        if (!match) continue;
        const [, role, id] = match;
        const type = expect(fn, [state], output[role] ?? ["u8"]);
        if (controls.some(control => control.id === id)) throw Error(`${spans.get(fn)}: duplicate control ${id}`);
        const parts = id.split("__");
        const leaf = parts.pop();
        const parent = parts.join("__");
        if (!leaf || (parts.length && !controls.some(c => c.id === parent && ["row", "column"].includes(c.role))))
            throw Error(`${spans.get(fn)}: expected a preceding row or column for ${id}`);
        const name = leaf[0].toUpperCase() + leaf.slice(1).replaceAll("_", " ");
        const control = {role, id, name, fn, type, parent};
        if (role === "switch") control.checked = `checked_${id}`;
        if (role === "progress") control.max = `maximum_${id}`;
        if (role === "button" && Object.hasOwn(functions, `enabled_${id}`)) control.enabled = `enabled_${id}`;
        if (Object.hasOwn(functions, `emphasis_${id}`)) control.emphasis = `emphasis_${id}`;
        for (const prop of ["enabled", "checked", "max", "emphasis"]) {
            if (control[prop]) expect(control[prop], [state], [prop === "max" ? "u8" : "bool"]);
        }
        controls.push(control);
    }
    if (!controls.length) throw Error(`${file}: expected application view functions`);
    return {state, message, effect, controls};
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
        const input = save("source.gilt", source);
        const events = save("events", run("scan", input, "0", "0"));
        const tokens = save("tokens", run("project", "tokens", input, events));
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
        const model = bindings(functions, pure("bodies"), file, source);
        const module = readFileSync(join(stage, "scalar.mjs"), "utf8") + "\n" + code;
        const native = targets.includes("native") ? pure("application-c") : undefined;
        return {model, module, source, native, title: basename(root)};
    } finally {
        rmSync(tmp, {recursive: true, force: true});
    }
}

export function mount(model, api, commit) {
    let state;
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
        const view = model.controls.map(({id, name, role, fn, checked, max, enabled, emphasis}) => {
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
        commit({state, view});
    }
    render(api.initial());
    return id => {
        if (!actions.has(id)) throw Error(`unknown button ${id}`);
        if (!actions.get(id).enabled) return;
        queue.push(actions.get(id).message);
        if (draining) return;
        draining = true;
        try {
            for (let i = 0; i < queue.length; i++) {
                if (i === 65536) throw Error("application exceeded 65536 messages in one activation");
                const {next, completion} = update(queue[i]);
                render(next);
                if (completion?.[0] === 1) queue.push(completion[1]);
            }
        } finally {
            queue.length = 0;
            draining = false;
        }
    };
}

if (process.argv[1] === runner) {
    try {
        const [, , project, ...buttons] = process.argv;
        if (!project) throw Error("usage: gilt replay PROJECT [BUTTON ...]");
        const {model, module} = compileApplication(project, []);
        const api = await import(`data:text/javascript;base64,${Buffer.from(module).toString("base64")}`);
        const activate = mount(model, api, frame => console.log(JSON.stringify(frame,
            (_, value) => typeof value === "bigint" ? String(value) : value)));
        for (const button of buttons) activate(button);
    } catch (error) {
        console.error(`gilt: ${error.message}`);
        process.exitCode = 2;
    }
}
