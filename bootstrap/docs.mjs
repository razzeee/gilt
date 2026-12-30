import {spawnSync} from "node:child_process";
import {createHash} from "node:crypto";
import {lstatSync, mkdirSync, mkdtempSync, renameSync, rmSync, writeFileSync} from "node:fs";
import {dirname, join, resolve} from "node:path";
import {fileURLToPath} from "node:url";
import {tmpdir} from "node:os";
import {resolvePackage, withPure} from "./package.mjs";

function overview(source) {
    const lines = [];
    for (const line of source.split(/\r?\n/)) {
        const text = line.trim();
        if (text && !text.startsWith("//")) break;
        if (text.startsWith("//!") && text.slice(3).trim()) lines.push(text.slice(3).trim());
    }
    return lines.join("\n");
}

function description(source, start) {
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

const runner = fileURLToPath(import.meta.url);

function prove(root, file, source) {
    const result = spawnSync(join(dirname(runner), "gilt-driver"), ["prove", file, "--json"],
        {cwd: root, encoding: "utf8", maxBuffer: 16777216});
    if (result.error || !result.stdout) return {status: "incomplete"};
    const report = JSON.parse(result.stdout);
    if (report.proof_mode !== "inline" || report.source_sha256 !== createHash("sha256").update(source).digest("hex") ||
        (report.status === "passed" && result.status !== 0))
        return {status: "incomplete", diagnostics: report.diagnostics};
    return report;
}

function proofFor(report, name) {
    const row = report.functions?.find(f => f.name === name);
    const proof = {status: "incomplete", mode: "inline", domain: "Declared parameter types and requires clauses"};
    if (row?.status === "verified" &&
        row.non_vacuity === "sat" && row.counterexample_query === "unsat") proof.status = "verified";
    if (row?.status === "failed") proof.status = "failed";
    const diagnostic = report.diagnostics?.find(d => d.function === name || d.code === "missing-dependency");
    if (diagnostic) proof.diagnostic = diagnostic;
    return proof;
}

function runExample(source, name) {
    const cwd = mkdtempSync(join(tmpdir(), "gilt-example-"));
    try {
        writeFileSync(join(cwd, "source.gilt"), source);
        writeFileSync(join(cwd, "gilt.json"), JSON.stringify({edition: 1, sources: ["source.gilt"],
            verify: {contracts: "contracts.json", proof: "required"}}));
        const id = `source.gilt::${name}`;
        const result = spawnSync(join(dirname(runner), "gilt-driver"), ["test", "--exact", id, "--json"],
            {cwd, encoding: "utf8"});
        const row = JSON.parse(result.stdout || "{}").results?.find(r => r.phase === "test" && r.id === id);
        if (result.status === 0 && row?.status === "passed") return "passed";
        return row?.status === "failed" ? "failed" : "incomplete";
    } finally {
        rmSync(cwd, {recursive: true, force: true});
    }
}

function testSpans(file, source) {
    const spans = new Map();
    for (const line of withPure(source, pure => pure("review")).trim().split("\n")) {
        const [, name, header, , , start, end] = line.split(" ");
        if (source.toString("utf8", +header, +header + 4) === "test")
            spans.set(`${file}::${name}`, {name, start: +start, end: +end});
    }
    return spans;
}

function selectedExamples(exports, sources, selection = {}) {
    const diagnostics = [];
    const invalid = (field, message) => ({file: "gilt.json", field, code: "example-selection", message});
    if (!selection || typeof selection !== "object" || Array.isArray(selection))
        return [invalid("package.examples", "Expected a map of public symbols to test IDs")];
    const modules = new Map();
    for (const [key, ids] of Object.entries(selection)) {
        const field = `package.examples.${key}`;
        if (!Object.hasOwn(exports, key) || !Array.isArray(ids)) {
            diagnostics.push(invalid(field, `Expected a public symbol and a list of test IDs for ${key}`));
            continue;
        }
        const symbol = exports[key];
        const file = symbol.file;
        if (!modules.has(file)) {
            const source = Buffer.from(sources[file]);
            modules.set(file, {source, spans: testSpans(file, source)});
        }
        const {source, spans} = modules.get(file);
        for (const [index, id] of ids.entries()) {
            if (!spans.has(id)) {
                diagnostics.push(invalid(`${field}[${index}]`, `No test ${JSON.stringify(id)} in ${file}`));
                continue;
            }
            const {name, start, end} = spans.get(id);
            const expression = source.toString("utf8", start, end);
            const [, call, callee, args, expected] =
                expression.match(/^((\w+)\s*\(([^()]*)\))\s*==\s*(.+)$/s) ?? [];
            const inputs = args?.trim() ? args.split(",").map(x => x.trim()) : [];
            if (callee !== symbol.name || ![...inputs, expected].every(x => /^(?:true|false|-?\d+(?:\.\d+)?)$/.test(x))) {
                diagnostics.push({file, start, end, expression, code: "example-shape",
                    message: `Expected ${symbol.name}(...) == value with literal inputs and result: ${expression}`});
                continue;
            }
            const status = runExample(source, name);
            symbol.examples.push({id, file, start, end, expression, call, inputs, expected, status});
            if (status !== "passed") diagnostics.push({file, start, end, expression,
                code: `example-${status}`, message: `Example ${id} ${status}: ${expression}`});
        }
    }
    return diagnostics;
}

export function documentation({api, inputs, proof, manifest}) {
    const {name, version, types} = api;
    const modules = Object.create(null);
    const exports = {};
    for (const {dependencies, ...symbol} of Object.values(api.exports)) {
        const {id, module, file, start} = symbol;
        const source = inputs[file];
        modules[module] ??= {file, overview: overview(source), proof_status: proof[file].status};
        exports[id] = {...symbol, description: description(Buffer.from(source), start),
            proof: proofFor(proof[file], symbol.name), examples: []};
    }
    const diagnostics = selectedExamples(exports, inputs, manifest?.package?.examples);
    return {schema_version: 1, name, version, types, modules, exports, diagnostics};
}

function escape(text) {
    return text.replaceAll("&", "&amp;").replaceAll("<", "&lt;").replaceAll(">", "&gt;")
        .replaceAll('"', "&quot;").replaceAll("'", "&#39;");
}

function layout([type, data]) {
    if (data.kind === "integer") return `${type}: ${data.min}..=${data.max}`;
    if (data.kind === "union") return `${type}: ` + data.variants.map(([name, payload]) =>
        payload ? `${name}(${payload})` : name).join(" | ");
    return type;
}

function renderSymbol(symbol) {
    const {id, file, start, end, description, parameters, returns, proof} = symbol;
    const signature = `${id}(${parameters.map(pair => pair.join(": ")).join(", ")}) -> ${returns}`;
    const clauses = ["requires", "ensures"].flatMap(key => symbol[key].map(expr => `  ${key} ${expr}`));
    const error = proof.diagnostic;
    return `<article id="${escape(id)}">
<h3>${escape(symbol.name)}</h3>
<p class="prose">${escape(description)}</p>
<pre><code>${escape([signature, ...clauses].join("\n"))}</code></pre>
<p><strong>Proof ${proof.status}</strong> (${proof.mode})<br>Scope: ${escape(proof.domain)}.</p>
${error ? `<p>${escape(error.message)}${error.expression ? `: <code>${escape(error.expression)}</code>` : ""}</p>` : ""}
${error?.counterexample ? `<p>Counterexample: <code>${escape(JSON.stringify(error.counterexample))}</code></p>` : ""}
<small>Source: ${escape(file)}, bytes ${start} to ${end} (exclusive)</small>
${symbol.examples.map(e => `<p><strong>Example ${e.status}</strong><br>
<small>${escape(e.id)}, bytes ${e.start} to ${e.end} (exclusive)</small></p>
<pre><code>${escape(e.call)}
Expected: ${escape(e.expected)}</code></pre>`).join("\n")}
</article>`;
}

const style = `
:root { color-scheme: light dark; --page:#fff; --ink:#150e29; --link:#61379e; --code:#fff9e1 }
@media (prefers-color-scheme: dark) {
  :root { --page:#150e29; --ink:#fff9e1; --link:#c99aff; --code:#33194f }
}
body { background:var(--page); color:var(--ink); font:1rem/1.6 Inter,system-ui,sans-serif;
  margin:auto; padding:2rem 5%; max-inline-size:66rem; overflow-wrap:anywhere }
h1,h2,h3 { font-family:"Space Grotesk",system-ui,sans-serif; line-height:1.2; margin:0 }
h1 { border-block-end:3px solid var(--link); padding-block-end:1rem; margin-block-end:1.5rem }
h2 { font-size:1.6rem }
h3 { font-size:1.25rem }
nav a { display:block; margin-block:.4rem }
a { color:var(--link); text-underline-offset:.2em }
:focus-visible { outline:3px solid var(--link); outline-offset:3px }
section,article { margin-block-end:2.5rem }
article { margin-block-start:2rem }
.prose { white-space:pre-line }
pre,code { font:1rem/1.5 "JetBrains Mono",ui-monospace,monospace; font-variant-ligatures:none }
pre { overflow:auto; background:var(--code); padding:1rem; border-inline-start:.25rem solid var(--link) }
nav { margin-block-end:2rem }
@media (min-width:48rem) {
  div { display:grid; grid-template-columns:1fr minmax(0,72ch); gap:3rem }
}`;

export function renderDocs({name, version, modules, exports, types}) {
    const title = escape(`${name} ${version}`);
    const symbols = Object.values(exports);
    return `<!doctype html>
<html lang="en"><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>${title} | gilt API</title><style>${style}</style></head>
<body><h1>${title}</h1>
<div><nav aria-label="Public API"><strong>Public API</strong>
${symbols.map(({id}) => `<a href="#${escape(id)}">${escape(id)}</a>`).join("\n")}
<a href="#types">Types</a></nav>
<main>${Object.entries(modules).map(([module, {overview, proof_status}]) => `<section>
<h2>${escape(module)}</h2><p class="prose">${escape(overview)}</p>
${proof_status === "passed" ? "" : `<p>Module verification ${escape(proof_status)}.</p>`}
${symbols.filter(s => s.module === module).map(renderSymbol).join("\n")}</section>`).join("\n")}
<section id="types"><h2>Types</h2>
<pre><code>${escape(Object.entries(types).map(layout).join("\n"))}</code></pre></section>
</main></div></body></html>\n`;
}

function preview(root, docs, open) {
    let dir = root;
    for (const part of [".gilt", "docs"]) {
        dir = join(dir, part);
        if (!lstatSync(dir, {throwIfNoEntry: false})) mkdirSync(dir);
        if (!lstatSync(dir).isDirectory()) throw Error(`${dir}: expected a directory`);
    }
    const page = join(dir, "index.html");
    const tmp = mkdtempSync(join(dir, "preview-"));
    try {
        const output = join(tmp, "index.html");
        writeFileSync(output, renderDocs(docs));
        renameSync(output, page);
    } finally {
        rmSync(tmp, {recursive: true, force: true});
    }
    console.log(page);
    if (open && spawnSync("xdg-open", [page], {stdio: "ignore"}).status !== 0)
        throw Error(`xdg-open could not open ${page}`);
}

if (process.argv[1] && resolve(process.argv[1]) === runner) {
    const args = process.argv.slice(3);
    const json = args.includes("--json");
    if (json) args.splice(args.indexOf("--json"), 1);
    const open = args.includes("--open");
    if (open) args.splice(args.indexOf("--open"), 1);
    try {
        if ((json && open) || args.length > 1 || args[0]?.startsWith("-"))
            throw Error("usage: gilt docs [PROJECT] [--open | --json]");
        const {root, api, inputs, manifest} = resolvePackage(args[0]);
        const proof = Object.fromEntries(Object.entries(inputs).map(([file, source]) =>
            [file, prove(root, file, source)]));
        const docs = documentation({api, inputs, proof, manifest});
        if (json) console.log(JSON.stringify(docs));
        else {
            preview(root, docs, open);
            for (const issue of docs.diagnostics)
                console.error(`${issue.file}: ${issue.field ?? `bytes ${issue.start}..${issue.end}`}: ${issue.message}`);
        }
        if (docs.diagnostics.length) process.exitCode = 1;
    } catch (error) {
        const diagnostics = error.diagnostics ?? [{code: "docs", message: error.message}];
        const exit = error.exit ?? 2;
        if (json) console.log(JSON.stringify({schema_version: 1, status: "invalid", exit, diagnostics}));
        else for (const issue of diagnostics) console.error([issue.file, issue.field, issue.message].filter(Boolean).join(": "));
        process.exitCode = exit;
    }
}
