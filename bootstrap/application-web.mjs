import {mkdirSync, rmSync, writeFileSync} from "node:fs";
import {join} from "node:path";
import {fileURLToPath} from "node:url";
import {compileApplication, mount} from "./application.mjs";

const html = `<!doctype html>
<html lang="en">
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>gilt application</title>
<link rel="stylesheet" href="./style.css">
<main></main>
<script type="module" src="./start.mjs"></script>
</html>
`;

const css = `:root {
    color-scheme: light dark;
    background: light-dark(#fff, #150e29);
    color: light-dark(#150e29, #fff9e1);
    font: 1.125rem/1.5 system-ui, sans-serif;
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
button:active {
    background: light-dark(#462571, #ffaa24);
}
button:focus-visible {
    outline: 3px solid light-dark(#61379e, #c99aff);
    outline-offset: 4px;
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
ul {
    max-block-size: 48svh;
    overflow: auto;
    padding-inline-start: 1.5em;
    margin-block: .5em 0;
}
li {
    padding-block: .5em;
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
        if (url.searchParams.get(field.name) !== value) {
            url.searchParams.set(field.name, value);
            history.pushState(null, "", url);
        }
        submit(value);
    }, {signal});
    window.addEventListener("popstate", () => restore(false), {signal});
    if (!resume) restore(true);
    return () => listeners.abort();
}

function start(model, api) {
    const root = document.querySelector("main");
    const outputs = new Map();
    const form = document.createElement("form");
    const field = document.createElement("input");
    const lists = new Map();
    for (const {id, role, name} of model.controls) {
        if (role === "field" || role === "submit") {
            if (!form.parentNode) root.append(form);
            if (role === "field") {
                const label = document.createElement("label");
                field.name = "q";
                label.append(name, field);
                form.append(label);
            } else {
                const button = document.createElement("button");
                button.type = "submit";
                button.textContent = name;
                form.append(button);
            }
        } else if (role === "list") {
            const section = document.createElement("section");
            const status = document.createElement("output");
            const list = document.createElement("ul");
            status.setAttribute("aria-label", name);
            list.setAttribute("aria-label", name);
            section.append(status, list);
            root.append(section);
            lists.set(id, {status, list, items: new Map()});
        } else if (role === "button") {
            const button = document.createElement("button");
            button.type = "button";
            button.textContent = name;
            button.addEventListener("click", () => activate(id));
            root.append(button);
        } else if (role === "text") {
            const label = document.createElement("label");
            const output = document.createElement("output");
            label.append(name, output);
            root.append(label);
            outputs.set(id, output);
        } else {
            throw Error(`unsupported control ${role}`);
        }
    }
    function render({view}) {
        for (const {id, role, text, required, rows, status} of view) {
            if (role === "field") field.required = required;
            if (role === "list") {
                const group = lists.get(id);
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
                        item = document.createElement("li");
                        item.append(document.createElement("a"));
                        group.items.set(row.id, item);
                    }
                    const link = item.firstChild;
                    if (link.textContent !== row.title) link.textContent = row.title;
                    if (link.getAttribute("href") !== row.href) link.href = row.href;
                    if (group.list.children[i] !== item) group.list.insertBefore(item, group.list.children[i] ?? null);
                });
            }
            if (role !== "text") continue;
            const output = outputs.get(id);
            if (output.textContent !== text) output.textContent = text;
        }
    }
    let activate = mount(model, api, render);
    const submit = model.controls.find(control => control.role === "submit");
    if (submit) return bindSearch(form, field, query => activate(submit.id, query), () => {
        activate = mount(model, api, render);
    });
}

export function buildWeb({model, module}, directory) {
    writeFileSync(join(directory, "index.html"), html);
    writeFileSync(join(directory, "style.css"), css);
    writeFileSync(join(directory, "application.mjs"), module);
    writeFileSync(join(directory, "start.mjs"), `import * as api from "./application.mjs";
${mount}
${bindSearch}
${start}
start(${JSON.stringify(model)}, api);
`);
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
    try {
        const compiled = compileApplication(process.argv[2], ["web"]);
        const directory = process.argv[6];
        mkdirSync(directory);
        try {
            buildWeb(compiled, directory);
        } catch (error) {
            rmSync(directory, {recursive: true, force: true});
            throw error;
        }
    } catch (error) {
        console.error(`gilt: ${error.message}`);
        process.exitCode = 2;
    }
}
