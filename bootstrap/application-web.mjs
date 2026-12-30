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
`;

function start(model, api) {
    const root = document.querySelector("main");
    const outputs = new Map();
    for (const {id, role, name} of model.controls) {
        if (role === "button") {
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
    const activate = mount(model, api, ({view}) => {
        for (const {id, role, text} of view) {
            if (role !== "text") continue;
            const output = outputs.get(id);
            if (output.textContent !== text) output.textContent = text;
        }
    });
}

export function buildWeb({model, module}, directory) {
    writeFileSync(join(directory, "index.html"), html);
    writeFileSync(join(directory, "style.css"), css);
    writeFileSync(join(directory, "application.mjs"), module);
    writeFileSync(join(directory, "start.mjs"), `import * as api from "./application.mjs";
${mount}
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
