import {execFileSync} from "node:child_process";
import {existsSync, mkdtempSync, readFileSync, realpathSync, rmSync, statSync, writeFileSync} from "node:fs";
import {tmpdir} from "node:os";
import {basename, dirname, join, relative, resolve} from "node:path";
import {fileURLToPath} from "node:url";

const runner = fileURLToPath(import.meta.url);
const stage = dirname(runner);

function projectRoot(path) {
    if (path.endsWith(".proof")) throw Error(`rename ${path} to use the .gilt extension`);
    let root = realpathSync(path);
    if (!statSync(root).isDirectory()) throw Error(`${path}: expected a project directory`);
    while (!existsSync(join(root, "gilt.json"))) {
        if (dirname(root) === root || existsSync(join(root, ".git"))) throw Error("no gilt.json found");
        root = dirname(root);
    }
    return root;
}

export function description(source, start) {
    const lines = source.subarray(0, start).toString().split(/\r?\n/);
    if (lines.pop().trim()) return "";
    const prose = [];
    while (lines.length) {
        const line = lines.pop().trim();
        if (!line.startsWith("///") || line.startsWith("////") || !line.slice(3).trim()) break;
        prose.push(line.slice(3).trim());
    }
    return prose.reverse().join("\n");
}

export function projectDiagnostics(report) {
    return report.results.filter(row => ["failed", "error", "incomplete"].includes(row.status))
        .map(row => ({file: row.id, code: row.code ?? row.phase, message: row.detail ?? `${row.phase} ${row.status}`,
            ...row.diagnostic}));
}

function projectFiles(root) {
    try {
        const output = execFileSync(join(stage, "gilt-driver"), ["check", "--json"],
            {cwd: root, stdio: ["ignore", "pipe", "pipe"], maxBuffer: 16777216});
        return JSON.parse(output).results.filter(row => row.phase === "types").map(row => row.id);
    } catch (error) {
        if (!error.stdout?.length) throw error;
        const report = JSON.parse(error.stdout);
        const diagnostics = projectDiagnostics(report);
        throw Object.assign(Error("project check failed"), {diagnostics, exit: report.exit});
    }
}

export function withPure(source, inspect) {
    const tmp = mkdtempSync(join(tmpdir(), "gilt-api-"));
    const run = (tool, ...args) => execFileSync(join(stage, tool), args,
        {stdio: ["ignore", "pipe", "pipe"], maxBuffer: 16777216});
    const save = (name, data) => {
        const path = join(tmp, name);
        writeFileSync(path, data);
        return path;
    };
    try {
        const input = save("source.gilt", source);
        const events = save("events", run("scan", input, "0", "0"));
        const tokens = save("tokens", run("project", "tokens", input, events));
        const pure = (mode, index = 0) => run("pure", tokens, events, mode, String(index),
            process.env.GILT_TOKEN_BYTES || "0").toString();
        return inspect(pure);
    } finally {
        rmSync(tmp, {recursive: true, force: true});
    }
}

function apiRow(row, names, size) {
    if (!/^\d+ \d+ \d+ \d+( \d+)* :( \d+)*$/.test(row)) throw Error("invalid API row");
    const [header, body] = row.split(" :");
    const [start, end, bodyStart, bodyEnd, ...contracts] = header.split(" ").map(Number);
    if (!(start < bodyStart && bodyStart < bodyEnd && bodyEnd < end && end <= size))
        throw Error("invalid declaration or body range");
    const lookup = index => {
        if (index >= names.length) throw Error("unknown call in API row");
        return names[index];
    };
    const contractCalls = contracts.map(lookup);
    const calls = [...contractCalls, ...body.split(" ").slice(1).map(lookup)];
    return {start, end, bodyStart, bodyEnd, calls, contractCalls};
}

export function readModule(root, file, module) {
    const source = readFileSync(join(root, file));
    try {
        const [contracts, api] = withPure(source, pure => [pure("contracts"), pure("api")]);
        const {functions} = JSON.parse(contracts);
        const names = Object.keys(functions);
        const rows = api.trim().split("\n");
        if (names.length && rows.length !== names.length) throw Error("incorrect API row count");
        const entries = new Map();
        for (const [index, name] of names.entries()) {
            const {bodyStart, bodyEnd, ...entry} = apiRow(rows[index], names, source.length);
            entries.set(name, {id: `${module}.${name}`, module, name, file, ...entry, ...functions[name],
                body: source.subarray(bodyStart, bodyEnd).toString()});
        }
        return {entries, source};
    } catch (cause) {
        throw Error(`${file}: cannot resolve package contracts: ${cause.stderr || cause.message}`, {cause});
    }
}

function addType(types, type) {
    if (Object.hasOwn(types, type)) return;
    const union = /^(Option|Result)<(.+)>$/.exec(type);
    if (union) {
        const [left, right] = union[2].split(", ");
        const variants = union[1] === "Option" ? [["None", null], ["Some", left]] : [["Ok", left], ["Err", right]];
        for (const [, payload] of variants) if (payload) addType(types, payload);
        types[type] = {kind: "union", variants};
    } else if (/^[iu]\d+$/.test(type)) {
        const signed = type.startsWith("i");
        const bound = 1n << BigInt(Number(type.slice(1)) - Number(signed));
        types[type] = {kind: "integer", min: signed ? String(-bound) : "0", max: String(bound - 1n)};
    } else {
        types[type] = {kind: type};
    }
}

function invalid(field, message) {
    const diagnostic = {file: "gilt.json", field, code: "package", message};
    throw Object.assign(Error(message), {diagnostics: [diagnostic]});
}

function metadata(pkg) {
    if (!pkg || typeof pkg !== "object" || Array.isArray(pkg)) invalid("package", "expected package metadata");
    const {name, version, exports} = pkg;
    if (typeof name !== "string" || !/^[a-z][a-z0-9]*(?:-[a-z0-9]+)*$/.test(name))
        invalid("package.name", "invalid package name: use lowercase words separated by hyphens");
    if (typeof version !== "string" || !/^(?:0|[1-9]\d*)(?:\.(?:0|[1-9]\d*)){2}$/.test(version))
        invalid("package.version", "invalid stable version: expected MAJOR.MINOR.PATCH without leading zeroes");
    if (!Array.isArray(exports) || !exports.length) invalid("package.exports", "expected at least one module");
    for (const [index, declaration] of exports.entries()) {
        const field = `package.exports[${index}]`;
        const {module, symbols} = declaration ?? {};
        if (typeof module !== "string" || !/^[\w-]+(?:\/[\w-]+)*$/.test(module))
            invalid(`${field}.module`, "invalid module: use a source-relative name without the .gilt extension");
        if (!Array.isArray(symbols) || !symbols.length) invalid(`${field}.symbols`, "expected function names");
        const seen = new Set();
        for (const [i, symbol] of symbols.entries()) {
            if (typeof symbol !== "string" || !/^[a-zA-Z_]\w*$/.test(symbol))
                invalid(`${field}.symbols[${i}]`, "invalid function name");
            if (seen.has(symbol)) invalid(`${field}.symbols[${i}]`, `duplicate export ${module}.${symbol}`);
            seen.add(symbol);
        }
    }
    return pkg;
}

export function resolvePackage(path = ".") {
    const root = projectRoot(path);
    let manifest;
    try {
        manifest = JSON.parse(readFileSync(join(root, "gilt.json")));
    } catch (error) {
        invalid("manifest", error.message);
    }
    const {name, version, exports: declarations} = metadata(manifest?.package);
    const files = projectFiles(root);
    const exports = {}, definitions = {}, types = {};
    const inputs = Object.create(null);
    for (const [index, {module, symbols}] of declarations.entries()) {
        const field = `package.exports[${index}]`;
        const matches = files.filter(file => manifest.sources.some(dir =>
            (relative(dir, file) || basename(file)) === `${module}.gilt`));
        if (!matches.length) invalid(`${field}.module`, `unresolved module ${module}`);
        if (matches.length > 1) invalid(`${field}.module`, `ambiguous module ${module}: ${matches.join(", ")}`);
        const [file] = matches;
        if (Object.hasOwn(inputs, file)) invalid(`${field}.module`, `duplicate module ${module} resolves to ${file}`);
        const {entries, source} = readModule(root, file, module);
        inputs[file] = source.toString();
        for (const [i, symbol] of symbols.entries()) {
            if (!entries.has(symbol)) invalid(`${field}.symbols[${i}]`, `unresolved export ${module}.${symbol} in ${file}`);
            const {body, calls, contractCalls, ...signature} = entries.get(symbol);
            const needed = new Set(contractCalls);
            const dependencies = [];
            for (const name of needed) {
                const {calls, contractCalls, ...definition} = entries.get(name);
                definitions[definition.id] = definition;
                dependencies.push(definition.id);
                for (const callee of calls) needed.add(callee);
            }
            exports[signature.id] = {...signature, dependencies: dependencies.sort()};
            for (const [, type] of signature.parameters) addType(types, type);
            addType(types, signature.returns);
        }
    }
    return {root, manifest, files, inputs, api: {schema_version: 1, name, version, exports, types, definitions}};
}

export function layout([type, data]) {
    if (data.kind === "integer") return `${type}: ${data.min}..=${data.max}`;
    if (data.kind === "union") return `${type}: ` + data.variants.map(([name, payload]) =>
        payload ? `${name}(${payload})` : name).join(" | ");
    return type;
}

export function promise(symbol) {
    if (!symbol) return "Not exported";
    const {id, parameters, returns} = symbol;
    const signature = `${id}(${parameters.map(pair => pair.join(": ")).join(", ")}) -> ${returns}`;
    const clauses = ["requires", "ensures"].flatMap(key => symbol[key].map(expr => `  ${key} ${expr}`));
    return [signature, ...clauses].join("\n");
}

export function showPromise(entry, prefix = "") {
    console.log(prefix + promise(entry));
    if (entry.dependencies.length) console.log(`  depends on ${entry.dependencies.join(", ")}`);
}

function show(api) {
    console.log(`${api.name} ${api.version}`);
    for (const entry of Object.values(api.exports)) showPromise(entry);
    for (const pair of Object.entries(api.types))
        if (["integer", "union"].includes(pair[1].kind)) console.log(layout(pair));
}

export function showWitness(witness) {
    const args = Object.entries(witness.inputs).map(([name, value]) => `${name}=${value}`);
    if (witness.result !== undefined) args.push(`result=${witness.result}`);
    if (witness.kind === "unsafe_contract") return `hypothetical: ${args.join(", ")}`;
    return `${args.join(", ")} allowed by ${witness.allowed_by}, not an observed execution`;
}

async function main() {
    const args = process.argv.slice(3);
    const json = args.includes("--json");
    if (json) args.splice(args.indexOf("--json"), 1);
    try {
        const command = args.shift();
        const {baseline, comparePackage, consumer, publish} = await import("./release.mjs");
        if (command === "consumer") {
            consumer(args, json);
        } else if (command === "baseline") {
            baseline(args, json);
        } else if (command === "publish") {
            await publish(args, json);
        } else if (command === "diff" || command === "bump") {
            comparePackage(command, args, json);
        } else if (command !== "api" || args.length > 1 || args[0]?.startsWith("-")) {
            throw Error("usage: gilt package api [PROJECT] [--json]");
        } else {
            const {api} = resolvePackage(args[0]);
            if (json) console.log(JSON.stringify(api));
            else show(api);
        }
    } catch (error) {
        const diagnostics = error.diagnostics ?? [{code: "package", message: error.message}];
        const exit = error.exit ?? 2;
        const status = error.status ?? "invalid";
        if (json) console.log(JSON.stringify({schema_version: 1, status, exit, diagnostics}));
        else for (const issue of diagnostics) {
            const witness = Object.entries(issue.counterexample ?? {}).map(([key, value]) => `${key}=${value}`);
            const version = issue.name && `${issue.name} ${issue.version}`;
            const range = issue.start != null && `bytes ${issue.start}..${issue.end}`;
            console.error([version, issue.file, issue.field, range, issue.message, issue.expression,
                issue.witness ? showWitness(issue.witness) : witness.join(", ")].filter(Boolean).join(": "));
        }
        process.exitCode = exit;
    }
}

if (process.argv[1] && resolve(process.argv[1]) === runner) main();
