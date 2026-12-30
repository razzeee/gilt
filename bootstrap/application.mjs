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
    for (const fn of Object.keys(functions)) {
        const match = /^(text|button)_(.+)$/.exec(fn);
        if (!match) continue;
        const [, role, id] = match;
        const type = expect(fn, [state], role === "button" ? [message] : scalars);
        if (controls.some(control => control.id === id)) throw Error(`${spans.get(fn)}: duplicate control ${id}`);
        const name = id[0].toUpperCase() + id.slice(1).replaceAll("_", " ");
        controls.push({role, id, name, fn, type});
    }
    if (!controls.length) throw Error(`${file}: expected text_ or button_ view functions`);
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
        const view = model.controls.map(({id, name, role, fn}) => {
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
    return id => {
        if (!actions.has(id)) throw Error(`unknown button ${id}`);
        queue.push(actions.get(id));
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
