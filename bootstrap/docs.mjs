import {spawnSync} from "node:child_process";
import {createHash} from "node:crypto";
import {lstatSync, mkdirSync, mkdtempSync, readFileSync, renameSync, rmSync, writeFileSync} from "node:fs";
import {dirname, join, resolve} from "node:path";
import {fileURLToPath} from "node:url";
import {checkReleaseVersion, compareReleases, guidePaths, readHistory, readInputs} from "./release.mjs";
import {tmpdir} from "node:os";
import {description, layout, promise, resolvePackage, withPure} from "./package.mjs";

function overview(source) {
    const lines = [];
    for (const line of source.split(/\r?\n/)) {
        const text = line.trim();
        if (text && !text.startsWith("//")) break;
        if (text.startsWith("//!") && text.slice(3).trim()) lines.push(text.slice(3).trim());
    }
    return lines.join("\n");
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
            const equality = expression.replace(/^\((.*)\)$/s, "$1").trim();
            const [, call, callee, args, expected] =
                equality.match(/^((\w+)\s*\(([^()]*)\))\s*==\s*(.+)$/s) ?? [];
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

const sources = Symbol("source files");

export function documentation({api, inputs, proof, manifest = JSON.parse(inputs["gilt.json"])}) {
    const {name, version, types} = api;
    const modules = Object.create(null);
    const exports = {};
    for (const {dependencies, ...symbol} of Object.values(api.exports)) {
        const {id, module, file, start} = symbol;
        const source = inputs[file];
        const verified = proof.results?.some(row => row.phase === "function" &&
            row.id === `${file}::${symbol.name}` && row.status === "verified");
        modules[module] ??= {file, overview: overview(source), proof_status: proof[file]?.status ?? proof.status};
        exports[id] = {...symbol, description: description(Buffer.from(source), start),
            source: `${name}-${version}-source-${module.replaceAll("/", ".")}.gilt`,
            proof: verified ? {status: "verified", mode: "inline", domain: "Declared parameter types and requires clauses"}
                : proofFor(proof[file] ?? {}, symbol.name), examples: []};
    }
    const guides = Object.fromEntries(Object.entries(inputs).filter(([file]) => /^guides\/[^/]*\.md$/.test(file)));
    const diagnostics = selectedExamples(exports, inputs, manifest?.package?.examples);
    return {schema_version: 1, name, version, types, modules, exports, guides, diagnostics, [sources]: inputs};
}

function escape(text) {
    return text.replaceAll("&", "&amp;").replaceAll("<", "&lt;").replaceAll(">", "&gt;")
        .replaceAll('"', "&quot;").replaceAll("'", "&#39;");
}

function renderHistory({introduced, history}) {
    if (!introduced) return "";
    return `<p>Introduced in ${introduced}</p>` + history.map(change => {
        const {baseline, version, reason, bump, witness} = change;
        const lines = [`${baseline}: ${promise(change.old)}`, `${version}: ${promise(change.new)}`];
        if (witness) {
            lines.push(`Input: ${JSON.stringify(witness.inputs)}`);
            if (witness.kind === "allowed_result")
                lines.push(`Allowed result in ${witness.allowed_by === "old" ? baseline : version}: ${witness.result}`);
            if (witness.kind === "unsafe_contract" && witness.result !== undefined)
                lines.push(`Hypothetical result: ${witness.result}`);
        }
        return `<details><summary>${version}: ${escape(reason)} (${bump ?? "incomplete"})</summary>
<pre><code>${escape(lines.join("\n"))}</code></pre></details>`;
    }).join("");
}

function renderSymbol(symbol) {
    const {id, file, start, end, description, proof} = symbol;
    const error = proof.diagnostic;
    return `<article id="${escape(id)}">
<h3>${escape(symbol.name)}</h3>
<p class="versions">Versions: <a aria-current="page" href="${symbol.page}#${escape(id)}">${symbol.version}</a></p>
<p class="prose">${escape(description)}</p>
<pre><code>${escape(promise(symbol))}</code></pre>
<p><strong>Proof ${proof.status}</strong> (${proof.mode})<br>Scope: ${escape(proof.domain)}.</p>
${error ? `<p>${escape(error.message)}${error.expression ? `: <code>${escape(error.expression)}</code>` : ""}</p>` : ""}
${error?.counterexample ? `<p>Counterexample: <code>${escape(JSON.stringify(error.counterexample))}</code></p>` : ""}
<small>Source: <a download href="${escape(symbol.source)}">${escape(file)}</a>, bytes ${start} to ${end} (exclusive)</small>
${symbol.examples.map(e => `<p><strong>Example ${e.status}</strong><br>
<small>${escape(e.id)}, bytes ${e.start} to ${e.end} (exclusive)</small></p>
<pre><code>${escape(e.call)}
Expected: ${escape(e.expected)}</code></pre>`).join("\n")}
${renderHistory(symbol)}
</article>`;
}

const style = `
:root { color-scheme: light dark; --page:#fff; --ink:#150e29; --link:#61379e; --code:#fff9e1; --current:#462571 }
@media (prefers-color-scheme: dark) {
  :root { --page:#150e29; --ink:#fff9e1; --link:#c99aff; --code:#33194f; --current:#ffda4b }
}
body { background:var(--page); color:var(--ink); font:1rem/1.6 Inter,system-ui,sans-serif;
  margin:auto; padding:2rem 5%; max-inline-size:66rem; overflow-wrap:anywhere }
h1,h2,h3 { font-family:"Space Grotesk",system-ui,sans-serif; line-height:1.2; margin:0 }
h1 { border-block-end:3px solid var(--link); padding-block-end:1rem; margin-block-end:1.5rem }
h2 { font-size:1.6rem }
h2,h3,nav strong { font-weight:600 }
h3 { font-size:1.25rem }
nav a { display:block; margin-block:.4rem }
nav strong { display:block; margin-block-start:1.25rem }
nav strong:first-child { margin-block-start:0 }
search { margin-block-end:2rem }
label { display:block; font-weight:600 }
input { font:inherit; inline-size:100%; padding:.45rem .75rem; margin-block:.4rem;
  background:var(--page); color:var(--ink); border:1px solid var(--link); border-radius:.3rem }
input::placeholder { color:var(--ink); opacity:.7 }
output { display:block }
ul { margin:0; padding-inline-start:1.25rem }
a { color:var(--link); text-underline-offset:.2em }
:focus-visible { outline:3px solid var(--link); outline-offset:3px }
section,article { margin-block-end:2.5rem }
article { margin-block-start:2rem }
.prose { white-space:pre-line }
.versions { display:flex; flex-wrap:wrap; gap:.75rem; align-items:baseline }
.versions [aria-current] { color:var(--current); background:var(--code); font-weight:600; padding-inline:.35rem }
summary { cursor:pointer; color:var(--link); margin-block:.5rem }
pre,code { font:1rem/1.5 "JetBrains Mono",ui-monospace,monospace; font-variant-ligatures:none }
pre { overflow:auto; background:var(--code); padding:1rem; border-inline-start:.25rem solid var(--link) }
nav { margin-block-end:2rem }
@media (min-width:48rem) {
  div { display:grid; grid-template-columns:1fr minmax(0,72ch); gap:3rem }
}`;

function guidePages({name, version, guides}) {
    return Object.entries(guides).map(([file, text], i) => {
        const heading = /^# ([^\r\n]+)\r?\n?/.exec(text);
        return {file, page: `${name}-${version}-guide-${i+1}.html`, title: heading?.[1] ?? file.slice(7, -3),
            body: text.slice(heading?.[0].length ?? 0)};
    });
}

const inline = /`([^`\n]+)`|\[([^\]\n]+)\]\(([^)\r\n]*)\)/g;

function guideTarget(api, target) {
    if (target.startsWith("#")) return api + target;
    return target.replace(/^(?:\.\/)*index\.html(?=#|$)/, api);
}

function localLink(target) {
    return /^[\w.#/-]+$/.test(target) && !target.startsWith("/") && !target.split("/").includes("..");
}

function renderGuide({title, body}, api) {
    const blocks = body.trim().split(/\r?\n\r?\n/).map(block => {
        if (block.startsWith("## ")) return `<h3>${escape(block.slice(3))}</h3>`;
        const prose = escape(block).replace(inline, (text, code, label, target) => {
            if (code) return `<code>${code}</code>`;
            if (!localLink(target)) return text;
            return `<a href="${guideTarget(api, target)}">${label}</a>`;
        });
        return `<p class="prose">${prose}</p>`;
    });
    return `<h2>${escape(title)}</h2>${blocks.join("\n")}`;
}

function renderApi({modules, exports, types, name, version, removals = []}) {
    const symbols = Object.values(exports);
    return `${Object.entries(modules).map(([module, {overview, proof_status}]) => `<section id="module-${escape(module)}">
<h2>${escape(module)}</h2><p class="prose">${escape(overview)}</p>
${proof_status === "passed" ? "" : `<p>Module verification ${escape(proof_status)}.</p>`}
${symbols.filter(s => s.module === module).map(s =>
        renderSymbol({...s, page: `${name}-${version}.html`, version})).join("\n")}</section>`).join("\n")}
<section id="types"><h2>Types</h2>
<pre><code>${escape(Object.entries(types).map(layout).join("\n"))}</code></pre></section>
${removals.length ? `<section><h2>Removed exports</h2>${removals.map(change =>
        `<h3><a href="${name}-${change.baseline}.html#${escape(change.id)}">${escape(change.id)}</a></h3>
${renderHistory({introduced: change.introduced, history: [change]})}`).join("")}</section>` : ""}`;
}

function searchIndex(packages) {
    const entries = [];
    for (const {docs, page, guides, label} of packages) {
        function add(title, href, text) {
            entries.push({label: `${label}: ${title}`, href, text});
        }
        for (const [module, {overview}] of Object.entries(docs.modules))
            add(module, `${page}#module-${module}`, overview);
        for (const {id, description} of Object.values(docs.exports))
            add(id, `${page}#${id}`, description);
        add("Types", `${page}#types`, Object.entries(docs.types).map(layout).join("\n"));
        for (const guide of guides) add(guide.title, guide.page, guide.body);
    }
    const catalog = packages.map(({docs, page}) => ({
        name: docs.name, version: docs.version, page, symbols: Object.keys(docs.exports)
    }));
    return {catalog, entries};
}

function searchScript({catalog, entries}) {
    return `const catalog = ${JSON.stringify(catalog).replaceAll("<", "\\u003c")};
function versionsFor(name, id) {
    return catalog.filter(pkg => pkg.name === name).map(({version, page, symbols}) =>
        ({version, href: symbols.includes(id) ? page + "#" + id : null}));
}
const entries = ${JSON.stringify(entries).replaceAll("<", "\\u003c")};
function searchDocs(query) {
    const term = query.trim().toLowerCase();
    if (!term) return [];
    return entries.filter(({label, text}) => (label + " " + text).toLowerCase().includes(term))
        .map(({label, href}) => ({label, href}));
}
if (typeof document !== "undefined") {
    const navigation = document.querySelector("nav");
    if (catalog.length > 1 && !navigation.querySelector(".packages")) {
        const heading = document.createElement("strong");
        heading.textContent = "Packages";
        navigation.append(heading);
        for (const {name, version, page} of catalog) {
            const link = document.createElement("a");
            link.textContent = name + " " + version;
            link.href = page;
            navigation.append(link);
        }
    }
    for (const article of document.querySelectorAll("article")) {
        const versions = article.querySelector(".versions");
        versions.replaceChildren("Versions: ");
        for (const {version, href} of versionsFor(document.body.dataset.package, article.id)) {
            const item = document.createElement(href ? "a" : "span");
            item.textContent = href ? version : version + " (not exported)";
            if (href) item.href = href;
            if (version === document.body.dataset.version) item.setAttribute("aria-current", "page");
            versions.append(item);
        }
    }
    const input = document.querySelector("input[type=search]");
    const results = document.querySelector("search ul");
    const count = document.querySelector("search output");
    function update() {
        const hits = searchDocs(input.value);
        count.textContent = !input.value.trim() ? "" : hits.length === 0 ? "No results" :
            hits.length === 1 ? "1 result" : hits.length + " results";
        results.replaceChildren();
        for (const {label, href} of hits) {
            const link = document.createElement("a");
            link.textContent = label;
            link.href = href;
            const item = document.createElement("li");
            item.append(link);
            results.append(item);
        }
    }
    input.addEventListener("input", update);
    update();
}
`;
}

function renderPage({docs, page, guides}, packages, guide) {
    const {name, version, exports} = docs;
    const api = guide ? page : "";
    const title = escape(`${name} ${version}`);
    const symbols = Object.values(exports);
    return `<!doctype html>
<html lang="en"><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>${guide ? `${escape(guide.title)} | ` : ""}${title} | gilt API</title><style>${style}</style>
<script defer src="search.js"></script></head>
<body data-package="${escape(name)}" data-version="${escape(version)}"><h1>${title}</h1>
<search><label for="query">Search package documentation</label>
<input type="search" id="query" placeholder="Symbol or phrase">
<output for="query"></output><ul></ul></search>
<div><nav aria-label="Documentation"><strong>Public API</strong>
${symbols.map(({id}) => `<a href="${api}#${escape(id)}">${escape(id)}</a>`).join("\n")}
<a href="${api}#types">Types</a>
${guides.length ? "<strong>Guides</strong>" : ""}
${guides.map(({page, title}) => `<a href="${page}">${escape(title)}</a>`).join("\n")}
${packages.length > 1 ? '<strong class="packages">Packages</strong>' + packages.map(({page, label}) =>
        `<a href="${page}">${escape(label)}</a>`).join("\n") : ""}</nav>
<main>${guide ? renderGuide(guide, api) : renderApi(docs)}
</main></div></body></html>\n`;
}

function site(records, current) {
    const packages = records.map(docs => ({
        docs, label: `${docs.name} ${docs.version}`, guides: guidePages(docs),
        page: `${docs.name}-${docs.version}.html`
    }));
    const index = searchIndex(packages);
    const files = new Map();
    for (const pkg of packages) {
        const {docs} = pkg;
        for (const symbol of Object.values(docs.exports)) files.set(symbol.source, docs[sources][symbol.file]);
        files.set(`${docs.name}-${docs.version}.json`, JSON.stringify(docs) + "\n");
        for (const guide of pkg.guides) files.set(guide.page, renderPage(pkg, [], guide));
        files.set(pkg.page, renderPage(pkg, []));
    }
    files.set("index.html", renderPage(packages.find(pkg => pkg.docs === current), packages));
    files.set("search.js", searchScript(index));
    return {files, packages, index};
}

export function renderSite(records, current = records.at(-1)) {
    return site(records, current).files;
}

function coverage(docs) {
    const diagnostics = [...docs.diagnostics];
    for (const [module, {file, overview}] of Object.entries(docs.modules)) {
        if (!overview) diagnostics.push({file, start: 0, end: 0, code: "missing-overview",
            message: `Missing //! module overview for ${module}`});
    }
    for (const {file, start, end, id, description} of Object.values(docs.exports)) {
        if (!description) diagnostics.push({file, start, end, code: "missing-description",
            message: `Missing /// description for ${id}`});
    }
    return diagnostics;
}

export function validateDocumentation(records, current = records.at(-1)) {
    const {files, packages, index} = site(records, current);
    const diagnostics = [];
    const anchors = new Map();
    for (const [file, text] of files) {
        if (file.endsWith(".html"))
            anchors.set(file, new Set(Array.from(text.matchAll(/<[^>]*\sid="([^"]+)"/g), m => m[1])));
    }
    function failure(page, href) {
        if (!localLink(href)) return "Unsafe or invalid link";
        const url = new URL(href, `file:///${page}`);
        const file = url.pathname.slice(1);
        if (!files.has(file)) return "Missing documentation file";
        if (href.includes("#") && !anchors.get(file)?.has(url.hash.slice(1))) return "Missing anchor";
    }
    const broken = new Set();
    for (const {docs, page, guides} of packages) {
        const {name, version} = docs;
        for (const issue of coverage(docs)) diagnostics.push({name, version, ...issue});
        for (const guide of guides) {
            const {file, body} = guide;
            const text = docs.guides[file];
            for (const match of body.matchAll(inline)) {
                const target = match[3];
                if (target === undefined || /^https?:\/\//i.test(target)) continue;
                const href = guideTarget(page, target);
                const reason = failure(guide.page, href);
                if (!reason) continue;
                const offset = text.length - body.length + match.index + match[0].length - target.length - 1;
                const start = Buffer.byteLength(text.slice(0, offset));
                diagnostics.push({name, version, file, start, end: start + Buffer.byteLength(target),
                    code: "broken-link", message: `${reason}: ${target}`});
                broken.add(`${guide.page}:${href}`);
            }
        }
    }
    function generated(file, href) {
        const reason = failure(file, href);
        if (reason && !broken.has(`${file}:${href}`))
            diagnostics.push({file, field: href, code: "broken-link", message: `${reason}: ${href}`});
    }
    for (const page of anchors.keys()) {
        for (const [, href] of files.get(page).matchAll(/<[^>]*\s(?:href|src)="([^"]*)"/g))
            generated(page, href);
    }
    for (const {href} of index.entries) generated("search.js", href);
    for (const {page, symbols} of index.catalog) {
        generated("search.js", page);
        for (const id of symbols) generated("search.js", `${page}#${id}`);
    }
    return diagnostics;
}

function preview(root, files, open) {
    let dir = root;
    for (const part of [".gilt", "docs"]) {
        dir = join(dir, part);
        if (!lstatSync(dir, {throwIfNoEntry: false})) mkdirSync(dir);
        if (!lstatSync(dir).isDirectory()) throw Error(`${dir}: expected a directory`);
    }
    const page = join(dir, "index.html");
    const inventory = ".generated.json";
    const path = join(dir, inventory);
    const previous = lstatSync(path, {throwIfNoEntry: false})?.isFile() ? JSON.parse(readFileSync(path)) : {};
    const hash = data => createHash("sha256").update(data).digest("hex");
    const generated = Object.fromEntries([...files].map(([file, text]) => [file, hash(text)]));
    const tmp = mkdtempSync(join(dir, "preview-"));
    try {
        writeFileSync(join(tmp, inventory), JSON.stringify(generated));
        for (const [file, text] of files) writeFileSync(join(tmp, file), text);
        for (const file of files.keys()) renameSync(join(tmp, file), join(dir, file));
        for (const [file, digest] of Object.entries(previous)) {
            if (files.has(file) || !/^[\w.-]+\.(?:html|json|gilt)$/.test(file)) continue;
            const obsolete = join(dir, file);
            if (lstatSync(obsolete, {throwIfNoEntry: false})?.isFile() && hash(readFileSync(obsolete)) === digest)
                rmSync(obsolete);
        }
        renameSync(join(tmp, inventory), path);
    } finally {
        rmSync(tmp, {recursive: true, force: true});
    }
    console.log(page);
    if (open && spawnSync("xdg-open", [page], {stdio: "ignore"}).status !== 0)
        throw Error(`xdg-open could not open ${page}`);
}

export function releaseDocs(releases, compare = compareReleases) {
    const symbols = new Map();
    let previous;
    return releases.map(release => {
        const docs = documentation(release);
        const {version, exports} = release.api;
        docs.removals = [];
        checkReleaseVersion(previous?.api.version, version);
        for (const id of Object.keys(exports)) {
            if (!symbols.has(id)) symbols.set(id, {introduced: version, history: []});
        }
        if (previous) {
            const {baseline, changes} = compare(previous, release);
            for (const change of changes) {
                const symbol = symbols.get(change.id);
                const item = {baseline, version, ...change};
                symbol.history.push(item);
                if (!change.new) docs.removals.push({introduced: symbol.introduced, ...item});
            }
        }
        for (const symbol of Object.values(docs.exports)) {
            const {introduced, history} = symbols.get(symbol.id);
            Object.assign(symbol, {introduced, history: [...history]});
        }
        previous = release;
        return docs;
    });
}

function projectDocs({root, api, inputs, manifest}, store) {
    const proof = Object.fromEntries(Object.entries(inputs).map(([file, source]) =>
        [file, prove(root, file, source)]));
    const record = {api, inputs: {...inputs, ...readInputs(root, ["gilt.json", ...guidePaths(root)])}, proof, manifest};
    return store ? releaseDocs([...readHistory(store, api.name, root), record]) : [documentation(record)];
}

if (process.argv[1] && resolve(process.argv[1]) === runner) {
    const args = process.argv.slice(3);
    const json = args.includes("--json");
    try {
        const include = [];
        let store;
        const positional = [];
        for (let i = 0; i < args.length; i++) {
            if (args[i] === "--store") {
                if (store || !args[i+1] || args[i+1].startsWith("-")) throw Error("expected one --store DIR");
                store = args[++i];
            } else if (args[i] !== "--include") positional.push(args[i]);
            else {
                const path = args[++i];
                if (!path || path.startsWith("-")) throw Error("--include requires a project directory");
                include.push(path);
            }
        }
        const open = positional.includes("--open");
        const check = positional.includes("--check");
        if (check) positional.splice(positional.indexOf("--check"), 1);
        if (json) positional.splice(positional.indexOf("--json"), 1);
        if (open) positional.splice(positional.indexOf("--open"), 1);
        if ((json && (open || include.length)) || (check && open) || positional.length > 1 || positional[0]?.startsWith("-"))
            throw Error("usage: gilt docs [PROJECT] [--store DIR] [--include PROJECT ...] [--open | --check] or gilt docs [PROJECT] [--store DIR] --json [--check]");
        const project = resolvePackage(positional[0]);
        const releases = projectDocs(project, store);
        const docs = releases.at(-1);
        if (json) {
            if (check) docs.diagnostics = validateDocumentation(releases, docs);
            console.log(JSON.stringify(docs));
            if (docs.diagnostics.length) process.exitCode = 1;
        } else {
            const records = [...releases, ...include.flatMap(path => projectDocs(resolvePackage(path)))];
            const seen = new Set();
            for (const {name, version} of records) {
                const key = `${name} ${version}`;
                if (seen.has(key)) throw Error(`duplicate package: ${key}`);
                seen.add(key);
            }
            if (!check) preview(project.root, renderSite(records, docs), open);
            const diagnostics = check ? validateDocumentation(records, docs) :
                records.flatMap(({name, version, diagnostics}) => diagnostics.map(issue => ({name, version, ...issue})));
            if (diagnostics.length) process.exitCode = 1;
            for (const issue of diagnostics) {
                const location = issue.field ?? `bytes ${issue.start}..${issue.end}`;
                const prefix = records.length > 1 && issue.name ? `${issue.name} ${issue.version}: ` : "";
                console.error(`${prefix}${issue.file}: ${location}: ${issue.message}`);
            }
        }
    } catch (error) {
        const diagnostics = error.diagnostics ?? [{code: "docs", message: error.message}];
        const exit = error.exit ?? 2;
        if (json) console.log(JSON.stringify({schema_version: 1, status: "invalid", exit, diagnostics}));
        else for (const issue of diagnostics) console.error([issue.file, issue.field, issue.message].filter(Boolean).join(": "));
        process.exitCode = exit;
    }
}
