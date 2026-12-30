import {createHash} from "node:crypto";
import {writeFileSync} from "node:fs";
import {join} from "node:path";
import {decoder, fetchRows, mount, valid, validateRows} from "./application-runtime.mjs";

const html = interactive => `<!doctype html>
<html lang="en">
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>gilt application</title>${interactive ? "" : '\n<base href="/">'}
<link rel="stylesheet" href="./style.css">
<main></main>
${interactive ? '<script type="module" src="./start.mjs"></script>' : ""}
</html>
`;

const css = `:root {
    color-scheme: light dark;
    background: light-dark(#fff, #150e29);
    color: light-dark(#150e29, #fff9e1);
    font: 1.125rem/1.5 system-ui, sans-serif;
    scroll-padding-block: .5em;
}
body {
    margin: 0;
    display: grid;
    place-items: center;
    min-block-size: 100svh;
}
main {
    display: grid;
    gap: 1rem;
    padding: 1rem;
    min-inline-size: 0;
    overflow-wrap: anywhere;
}
label {
    display: flex;
    flex-wrap: wrap;
    align-items: baseline;
    justify-content: space-between;
    column-gap: 1em;
}
output {
    font: 700 2em/1.1 system-ui, sans-serif;
    font-variant-numeric: tabular-nums;
}
button {
    font: inherit;
    font-weight: 600;
    padding: .6em min(1.4em, 8vi);
    border: 0;
    border-radius: .5em;
    background: light-dark(#61379e, #ffda4b);
    color: light-dark(#fff9e1, #150e29);
}
button:disabled {
    background: light-dark(#eeeaf5, #33194f);
    color: light-dark(#635973, #c99aff);
}
button:enabled:active {
    background: light-dark(#462571, #ffaa24);
}
:focus-visible {
    outline: 3px solid light-dark(#61379e, #c99aff);
    outline-offset: 4px;
}
.column, .row {
    display: flex;
    min-inline-size: 0;
}
.column { flex-direction: column; }
.row { flex-wrap: wrap; align-items: center; }
.emphasis { font-size: 1.25em; font-weight: 700; color: light-dark(#462571, #ffda4b); }
button.emphasis { font-size: inherit; color: light-dark(#fff9e1, #150e29); }
.toggle {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto;
    align-items: center;
    min-block-size: 2.4em;
    cursor: pointer;
}
input[role=switch] {
    appearance: none;
    font: inherit;
    margin: 0;
    border-radius: 2em;
    padding: .18em;
    inline-size: 2.5em;
    background: #736b80;
}
input[role=switch]::before {
    content: "";
    display: block;
    inline-size: 1em;
    block-size: 1em;
    border-radius: 50%;
    background: white;
}
input[role=switch]:checked { background: light-dark(#61379e, #ffda4b); }
input[role=switch]:checked::before { margin-inline-start: auto; background: light-dark(white, #150e29); }
@media (forced-colors: active) {
    input[role=switch] { appearance: auto; }
}
.meter { flex: 1; min-inline-size: 0; align-items: center; }
progress {
    inline-size: 100%;
    accent-color: light-dark(#61379e, #ffda4b);
}
@media (prefers-reduced-motion: reduce) {
    progress { transition: none; animation: none; }
}
main:has(form) {
    inline-size: min(32rem, 100vi - 2rem);
    align-self: start;
}
form {
    display: flex;
    flex-wrap: wrap;
    gap: .75rem;
    align-items: end;
}
form label {
    display: grid;
    justify-content: stretch;
    flex: 1 1 12em;
    min-inline-size: 0;
    gap: .35em;
}
form input {
    font: inherit;
    padding: .5em;
    min-inline-size: 0;
}
section output {
    font: inherit;
    font-weight: 600;
}
section button:not([hidden]) {
    display: block;
    margin-block-start: .5em;
}
ul {
    max-block-size: max(48svh, 8em);
    overflow: auto;
    padding-inline-start: 1.5em;
    padding-inline-end: .5em;
    scroll-padding-block: .5em;
    margin-block: .5em 0;
}
li {
    padding-block: .5em;
}
.compact li {
    padding-block: .1em;
}
li a {
    display: block;
}
a {
    color: light-dark(#61379e, #c99aff);
}
`;

export function bindSearch(form, field, submit, reset, {resume = false} = {}) {
    const listeners = new AbortController();
    const {signal} = listeners;
    function restore(initial) {
        const query = new URLSearchParams(location.search).get(field.name);
        if (query === null || /[\r\n\0]/.test(query)) {
            field.value = "";
            if (!initial) reset();
        } else {
            field.value = query;
            submit(query);
        }
    }
    form.addEventListener("submit", event => {
        event.preventDefault();
        const url = new URL(location.href);
        const value = field.value;
        if (submit(value) === false) return;
        if (url.searchParams.get(field.name) !== value) {
            url.searchParams.set(field.name, value);
            history.pushState(null, "", url);
        }
    }, {signal});
    window.addEventListener("popstate", () => restore(false), {signal});
    if (!resume) restore(true);
    return () => listeners.abort();
}

function start(model, api, version) {
    const root = document.querySelector("main");
    if (root.dataset.active) return;
    const form = root.querySelector("form") ?? document.createElement("form");
    const data = root.querySelector("#catalog-state");
    if (form.parentNode && (!data || root.dataset.version !== version || api.$version !== version)) {
        const warning = document.createElement("p");
        warning.role = "alert";
        warning.textContent = "The page and search script have different versions. You can still search with the form.";
        root.prepend(warning);
        return;
    }
    root.dataset.active = "true";
    const listeners = new AbortController();
    const {signal} = listeners;
    const nodes = new Map();
    const snapshot = data && JSON.parse(data.textContent);
    if (snapshot?.rows) snapshot.rows = validateRows(snapshot.rows, "catalog-state");
    const field = form.elements.q ?? document.createElement("input");
    const sections = Array.from(root.querySelectorAll("section"));
    const cancel = document.createElement("button");
    const lists = new Map();
    const {preference} = model;
    const key = preference && `gilt:${preference.app}:${preference.id}`;
    const error = document.createElement("div");
    error.role = "alert";
    error.hidden = true;
    for (const {id, role, name, parent} of model.controls) {
        const container = parent ? nodes.get(parent) : root;
        const existing = snapshot && root.querySelector(`[data-control="${id}"]`);
        let node = existing;
        if (role === "field" || role === "submit") {
            if (!form.parentNode) container.append(form);
            if (role === "field") {
                node = field;
                if (!field.parentNode) {
                    const label = document.createElement("label");
                    field.name = "q";
                    label.append(name, field);
                    form.append(label);
                }
            } else {
                node = form.querySelector("button") ?? document.createElement("button");
                node.type = "submit";
                node.textContent = name;
                if (!node.parentNode) form.append(node);
                if (model.service) {
                    cancel.type = "button";
                    cancel.textContent = "Cancel";
                    cancel.addEventListener("click", () => {
                        activate.cancel();
                        field.focus();
                    }, {signal});
                    form.append(cancel);
                }
            }
        } else if (role === "list") {
            const section = sections.shift() ?? document.createElement("section");
            const status = section.querySelector("output") ?? document.createElement("output");
            const list = section.querySelector("ul") ?? document.createElement("ul");
            status.setAttribute("aria-label", name);
            list.setAttribute("aria-label", name);
            if (!status.parentNode) section.append(status, list);
            let retry;
            if (model.service) {
                retry = document.createElement("button");
                retry.type = "button";
                retry.textContent = "Retry";
                retry.addEventListener("click", () => {
                    field.focus();
                    activate.retry();
                }, {signal});
                section.insertBefore(retry, list);
            }
            node = section;
            if (!section.parentNode) container.append(section);
            lists.set(id, {status, retry, list, items: new Map(), existing: Array.from(list.children)});
        } else if (role === "button") {
            const button = existing || document.createElement("button");
            button.type = "button";
            button.disabled = false;
            button.textContent = name;
            button.addEventListener("click", () => activate(id), {signal});
            node = button;
            if (!existing) container.append(node);
        } else if (existing && role !== "switch") {
            nodes.set(id, existing);
            continue;
        } else if (role === "text") {
            const label = document.createElement("label");
            const output = document.createElement("output");
            label.append(name, output);
            container.append(label);
            node = output;
        } else if (role === "row" || role === "column") {
            node = document.createElement("div");
            node.className = role;
            container.append(node);
        } else if (role === "notice") {
            node = document.createElement("div");
            node.role = "status";
            container.append(node);
        } else if (role === "switch") {
            const label = existing?.parentNode ?? document.createElement("label");
            label.className = "toggle";
            node = existing || document.createElement("input");
            node.disabled = false;
            node.type = "checkbox";
            node.role = "switch";
            node.addEventListener("change", () => {
                activate(id);
                if (id !== preference?.id) return;
                try {
                    localStorage.setItem(key, node.checked ? "1" : "0");
                    error.hidden = true;
                } catch {
                    error.hidden = false;
                    error.textContent = `Could not save ${name}.`;
                }
            }, {signal});
            if (!existing) {
                label.append(name, node);
                container.append(label);
            }
            if (id === preference?.id) label.after(error);
        } else if (role === "progress") {
            const label = document.createElement("label");
            label.className = "meter";
            node = document.createElement("progress");
            node.setAttribute("aria-label", name);
            const count = document.createElement("span");
            count.role = "status";
            label.append(name, count, node);
            container.append(label);
        } else {
            throw Error(`unsupported control ${role}`);
        }
        nodes.set(id, node);
    }
    function render({view}) {
        for (const item of view) {
            const node = nodes.get(item.id);
            if (item.emphasis !== undefined) node.classList.toggle("emphasis", item.emphasis);
            if (item.enabled !== undefined) node.disabled = !item.enabled;
            if (item.gap !== undefined) node.style.gap = `${item.gap}px`;
            if (item.role === "switch") node.checked = item.checked;
            if (item.role === "progress") {
                node.max = item.max;
                node.value = item.value;
                const count = `${item.value} of ${item.max}`;
                if (node.previousSibling.textContent !== count) node.previousSibling.textContent = count;
            }
            if (item.role === "text" || item.role === "notice") {
                const text = item.text ?? (item.visible ? item.name : "");
                if (node.textContent !== text) node.textContent = text;
            }
            const {id, role, required, rows, status} = item;
            if (role === "field") field.required = required;
            if (role === "list") {
                cancel.hidden = !item.loading;
                const group = lists.get(id);
                if (group.retry) group.retry.hidden = !item.failed;
                group.list.classList.toggle("compact", !!item.compact);
                if (group.status.textContent !== status) group.status.textContent = status;
                const visible = new Set(rows.map(row => row.id));
                for (const [key, item] of group.items) {
                    if (!visible.has(key)) {
                        item.remove();
                        group.items.delete(key);
                    }
                }
                rows.forEach((row, i) => {
                    let item = group.items.get(row.id);
                    if (!item) {
                        item = group.existing[i] ?? document.createElement("li");
                        if (!item.firstChild) item.append(document.createElement("a"));
                        group.items.set(row.id, item);
                    }
                    const link = item.firstChild;
                    if (link.textContent !== row.title) link.textContent = row.title;
                    if (link.getAttribute("href") !== row.href) link.href = row.href;
                    if (group.list.children[i] !== item) group.list.insertBefore(item, group.list.children[i] ?? null);
                });
                group.existing.length = 0;
            }
        }
    }
    let activate = mount(model, api, render, fetchRows, snapshot);
    if (preference) {
        let saved;
        try {
            saved = localStorage.getItem(key);
        } catch {
            saved = null;
        }
        if ((saved === "0" || saved === "1") && nodes.get(preference.id).checked !== (saved === "1"))
            activate(preference.id);
    }
    const unbind = model.submit && bindSearch(form, field, query => activate(model.submit, query), () => {
        activate.dispose();
        const checked = preference && nodes.get(preference.id).checked;
        activate = mount(model, api, render);
        if (preference && nodes.get(preference.id).checked !== checked) activate(preference.id);
    }, {resume: !!snapshot});
    function dispose() {
        listeners.abort();
        unbind?.();
        activate.dispose();
    }
    window.addEventListener("pagehide", event => {
        if (event.persisted) activate.cancel();
        else dispose();
    }, {signal});
    return dispose;
}

function escapeHtml(text) {
    return text.replaceAll("&", "&amp;").replaceAll("<", "&lt;").replaceAll(">", "&gt;")
        .replaceAll('"', "&quot;").replaceAll("'", "&#39;");
}

function renderCatalog(model, view, state) {
    const field = view[model.field];
    const submit = view.find(c => c.id === model.submit);
    const form = `<form method="get" action="/">
<label>${escapeHtml(field.name)}<input name="q" value="${escapeHtml(state.query ?? field.value)}"${field.required ? " required" : ""}></label>
<button type="submit">${escapeHtml(submit.name)}</button>
</form>`;
    const children = new Map();
    for (const [index, control] of model.controls.entries()) {
        if (!children.has(control.parent)) children.set(control.parent, []);
        children.get(control.parent).push({...control, ...view[index]});
    }
    function render({role, id, name, status, rows, text, gap, visible, checked, value, max, emphasis}) {
        const label = escapeHtml(name);
        const attr = `data-control="${escapeHtml(id)}"`;
        const style = emphasis ? ' class="emphasis"' : "";
        switch (role) {
        case "field": return form;
        case "submit": return "";
        case "list": {
            const items = rows.map(row =>
                `<li><a href="${escapeHtml(row.href)}">${escapeHtml(row.title)}</a></li>`).join("");
            return `<section><output aria-label="${label}">${escapeHtml(status)}</output><ul aria-label="${label}">${items}</ul></section>`;
        }
        case "column":
        case "row":
            return `<div ${attr} class="${role}${emphasis ? " emphasis" : ""}" style="gap:${gap}px">${(children.get(id) ?? []).map(render).join("")}</div>`;
        case "notice": return `<div ${attr}${style} role="status">${visible ? label : ""}</div>`;
        case "text": return `<label>${label}<output ${attr}${style}>${escapeHtml(text)}</output></label>`;
        case "button": return `<button ${attr}${style} type="button" disabled>${label}</button>`;
        case "switch":
            return `<label class="toggle">${label}<input ${attr}${style} type="checkbox" role="switch" disabled${checked ? " checked" : ""}></label>`;
        case "progress":
            return `<label class="meter">${label}<span role="status">${value} of ${max}</span><progress ${attr}${style} aria-label="${label}" value="${value}" max="${max}"></progress></label>`;
        default: throw Error(`unsupported server control ${role}`);
        }
    }
    const data = JSON.stringify(state).replaceAll("<", "\\u003c");
    return [...children.get("").map(render), `<script type="application/json" id="catalog-state">${data}</script>`,
        '<script type="module" src="./start.mjs"></script>'].join("\n");
}

function serveCatalog(model, api, template, version) {
    const assets = new Map(["style.css", "application.mjs", "start.mjs"].map(name =>
        ["/" + name, {type: name.endsWith(".css") ? "text/css" : "text/javascript",
            bytes: readFileSync(new URL(name, import.meta.url))}]));
    const server = createServer(async (request, response) => {
        function send(status, body, type = "text/html") {
            response.writeHead(status, {"Content-Type": `${type}; charset=utf-8`});
            response.end(type === "text/html" ? template.replace("<main></main>",
                () => `<main data-version="${version}">${body}</main>`) : body);
        }
        try {
            const [path, search = ""] = request.url.split(/\?(.*)/s);
            const asset = assets.get(path);
            const known = !!asset || path === "/" || path === "/index.html";
            const queries = new URLSearchParams(search).getAll("q");
            let valid;
            try {
                valid = queries.length <= 1 && !/[\r\n\0]/.test(decodeURIComponent(search));
            } catch {
                valid = false;
            }
            const status = api.http_status(known, request.method === "GET", valid);
            if (status !== 200) {
                if (status === 405) response.setHeader("Allow", "GET");
                const reason = {
                    400: "Invalid search. Enter one line of text.",
                    404: "Page not found.",
                    405: "Use GET to search the catalog.",
                };
                return send(status, `<p>${reason[status]}</p><a href="/">Search the catalog</a>`);
            }
            if (asset) return send(status, asset.bytes, asset.type);
            let frame, rows, failureStatus = 502;
            async function transport(...args) {
                try {
                    rows = await fetchRows(...args);
                    return rows;
                } catch (error) {
                    if (error.name === "AbortError" || error.name === "TimeoutError") failureStatus = 504;
                    throw error;
                }
            }
            const activate = mount(model, api, next => { frame = next; }, transport);
            response.once("close", activate.dispose);
            if (queries.length) await activate(model.submit, queries[0]);
            if (response.destroyed) return;
            const failed = frame.view.some(item => item.role === "list" && item.failed);
            const state = {query: queries[0] ?? null, rows, failed};
            send(failed ? failureStatus : status, renderCatalog(model, frame.view, state));
        } catch {
            send(500, '<p>Could not display the catalog.</p><a href="/">Try again</a>');
        }
    });
    server.listen(Number(process.argv[2] ?? 8000), "127.0.0.1", () => {
        console.log(`http://127.0.0.1:${server.address().port}/`);
    });
}

function runtime() {
    return `import * as api from "./application.mjs";
${decoder}
${valid}
${validateRows}
${fetchRows}
${mount}`;
}

export function buildServer(compiled, directory) {
    const {controls} = compiled.model;
    if (!controls.some(c => c.role === "list") || !controls.some(c => c.role === "field"))
        throw Error("server requires a catalog form and list");
    const version = buildWeb(compiled, directory);
    writeFileSync(join(directory, "server.mjs"), `import {createServer} from "node:http";
import {readFileSync} from "node:fs";
${runtime()}
${escapeHtml}
${renderCatalog}
${serveCatalog}
serveCatalog(${JSON.stringify(compiled.model)}, api, ${JSON.stringify(html(false))}, "${version}");
`);
}

export function buildWeb({model, module}, directory) {
    writeFileSync(join(directory, "index.html"), html(true));
    writeFileSync(join(directory, "style.css"), css);
    const client = `${runtime()}
${bindSearch}
${start}
`;
    const version = createHash("sha256").update(client).update(String(renderCatalog))
        .update(JSON.stringify(model)).update(module).digest("hex");
    writeFileSync(join(directory, "application.mjs"), `${module}\nexport const $version = "${version}";\n`);
    writeFileSync(join(directory, "start.mjs"), `${client}start(${JSON.stringify(model)}, api, "${version}");\n`);
    return version;
}
