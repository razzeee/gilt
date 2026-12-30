import {execFileSync, spawnSync} from "node:child_process";
import {createHash, randomUUID} from "node:crypto";
import {closeSync, existsSync, fchmodSync, fsyncSync, lstatSync, mkdirSync, mkdtempSync, openSync, readFileSync,
    readdirSync, realpathSync, renameSync, rmSync, statSync, writeFileSync} from "node:fs";
import {tmpdir} from "node:os";
import {basename, dirname, isAbsolute, join, normalize} from "node:path";
import {fileURLToPath} from "node:url";
import {isDeepStrictEqual} from "node:util";
import {description, projectDiagnostics, readModule, resolvePackage, showPromise, showWitness, withPure} from "./package.mjs";

const driver = fileURLToPath(new URL("gilt-driver", import.meta.url));
const digest = bytes => createHash("sha256").update(bytes).digest("hex");
const verified = new WeakMap();

function local(file) {
    if (!file || isAbsolute(file) || normalize(file) !== file || file.split("/").includes(".."))
        throw Error(`expected a project-relative path: ${file}`);
    return file;
}

export function guidePaths(root) {
    const guides = join(root, "guides");
    if (!existsSync(guides)) return [];
    if (realpathSync(guides) !== guides) throw Error("linked package input: guides");
    return readdirSync(guides).sort().filter(name => name.endsWith(".md")).map(name => `guides/${name}`);
}

export function readInputs(root, paths) {
    return Object.fromEntries(paths.map(file => {
        const path = join(root, local(file));
        if (realpathSync(path) !== path) throw Error(`linked package input: ${file}`);
        const bytes = readFileSync(path);
        const text = bytes.toString();
        if (!Buffer.from(text).equals(bytes)) throw Error(`${file}: expected UTF-8`);
        return [file, text];
    }));
}

function capture({root, manifest, files}) {
    for (const dir of manifest.sources) local(dir);
    const inputs = readInputs(root, ["gilt.json", ...files, manifest.verify.contracts,
        ...Object.values(manifest.verify.examples ?? {}), ...guidePaths(root)]);
    if (!isDeepStrictEqual(JSON.parse(inputs["gilt.json"]), manifest)) throw Error("manifest changed during capture");
    return inputs;
}

function checkEvidence(record, name, version) {
    const {schema_version, api, inputs, files, compiler, proof} = record;
    const manifest = JSON.parse(inputs["gilt.json"]);
    if (schema_version !== 1 || api.schema_version !== 1 || api.name !== name || api.version !== version ||
        manifest.package.name !== name || manifest.package.version !== version || !compiler ||
        !Array.isArray(files) || !files.length || !Object.keys(api.exports).length ||
        !api.types || !api.definitions) throw Error(`invalid ${name} ${version} release evidence`);
    const required = [...files, manifest.verify.contracts, ...Object.values(manifest.verify.examples ?? {})];
    for (const file of required)
        if (typeof inputs[local(file)] !== "string") throw Error(`missing release input: ${file}`);
    const passed = (phase, id, status) => proof.results.some(row =>
        row.phase === phase && row.id === id && row.status === status);
    if (proof.schema_version !== 2 || proof.command !== "verify" || proof.exit !== 0 ||
        proof.status !== "passed" || !passed("scope", "project", "selected") ||
        proof.results.filter(row => row.phase === "proof").length !== files.length ||
        files.some(file => !passed("proof", file, "passed")))
        throw Error(`incomplete project proof for ${name} ${version}`);
    for (const entry of Object.values(api.exports)) {
        if (!files.includes(entry.file) || !passed("function", `${entry.file}::${entry.name}`, "verified"))
            throw Error(`missing proof for ${entry.id}`);
    }
}

function verify(root) {
    const run = spawnSync(driver, ["verify", ".", "--json"], {cwd: root, encoding: "utf8", maxBuffer: 16777216});
    if (run.error) throw run.error;
    if (!run.stdout) throw Object.assign(Error(run.stderr || "verification incomplete"), {exit: 3, status: "incomplete"});
    const report = JSON.parse(run.stdout);
    if (run.status !== 0 || report.status !== "passed") {
        const diagnostics = projectDiagnostics(report);
        throw Object.assign(Error("candidate verification failed"), {diagnostics, exit: run.status, status: report.status});
    }
    return report;
}

function verifySnapshot(inputs, files) {
    const manifest = JSON.parse(inputs["gilt.json"]);
    for (const file of [manifest.verify.contracts, ...Object.values(manifest.verify.examples ?? {})]) local(file);
    const root = mkdtempSync(join(tmpdir(), "gilt-release-"));
    try {
        for (const dir of manifest.sources) {
            if (!files.includes(dir)) mkdirSync(join(root, local(dir)), {recursive: true});
        }
        for (const [file, text] of Object.entries(inputs)) {
            const target = join(root, local(file));
            mkdirSync(dirname(target), {recursive: true});
            writeFileSync(target, text, {flag: "wx"});
        }
        const project = resolvePackage(root);
        if (!isDeepStrictEqual(project.files, files) || !isDeepStrictEqual(capture(project), inputs))
            throw Error("project inputs differ from captured evidence");
        return {api: project.api, proof: verify(root)};
    } finally {
        rmSync(root, {recursive: true, force: true});
    }
}

export function verifyCandidate(path) {
    const project = resolvePackage(path);
    const inputs = capture(project);
    const {api, proof} = verifySnapshot(inputs, project.files);
    const compiler = execFileSync(driver, ["--version"], {encoding: "utf8"}).trim();
    const record = {schema_version: 1, api, inputs, files: project.files, compiler, proof};
    checkEvidence(record, api.name, api.version);
    verified.set(record, {root: project.root, digest: digest(JSON.stringify(record))});
    return record;
}

export function checkReleaseVersion(previous, version) {
    if (!previous) {
        if (version !== "1.0.0") throw Error("expected first release 1.0.0");
        return;
    }
    if (typeof version !== "string" || !/^[1-9]\d*(?:\.(?:0|[1-9]\d*)){2}$/.test(version))
        throw Error(`invalid stable release version: ${version}`);
    const old = previous.split(".").map(BigInt);
    for (const [i, part] of version.split(".").map(BigInt).entries()) {
        if (part > old[i]) return;
        if (part < old[i]) break;
    }
    throw Error(`release ${version} must be newer than ${previous}`);
}

function checkInventory(name, releases, docs) {
    const required = new Set(["index.html", "search.js"]);
    for (const {record: {api, inputs}} of releases) {
        const prefix = `${name}-${api.version}`;
        required.add(`${prefix}.html`);
        required.add(`${prefix}.json`);
        for (const {module, file} of Object.values(api.exports)) {
            const path = `${prefix}-source-${module.replaceAll("/", ".")}.gilt`;
            required.add(path);
            if (docs.has(path) && docs.get(path).toString() !== inputs[file])
                throw Error(`${path}: source differs from release evidence`);
        }
        let guide = 0;
        for (const path of Object.keys(inputs))
            if (/^guides\/[^/]*\.md$/.test(path)) required.add(`${prefix}-guide-${++guide}.html`);
    }
    if (required.size !== docs.size || [...required].some(file => !docs.has(file)))
        throw Error(`incomplete documentation for ${name}`);
}

function loadHistory(store, name, root) {
    const base = realpathSync(store);
    const directory = join(base, local(name));
    if (base === root || directory === root || directory.startsWith(join(root, "/")))
        throw Error("keep the trusted release store outside the project");
    const read = file => {
        const path = join(directory, file);
        if (realpathSync(path) !== path) throw Error(`linked release evidence: ${path}`);
        return readFileSync(path);
    };
    const index = read("history.json");
    const history = JSON.parse(index);
    if (history?.schema_version !== 1 || history.name !== name || !Array.isArray(history.releases) ||
        Object.keys(history).length !== (history.docs ? 4 : 3))
        throw Error(`invalid release history for ${name}`);
    const entries = new Set(readdirSync(directory));
    entries.delete("history.json");
    let previous;
    const releases = history.releases.map(({version, sha256}) => {
        checkReleaseVersion(previous, version);
        const file = `${version}.json`;
        const bytes = read(file);
        if (digest(bytes) !== sha256) throw Error(`${file}: release digest mismatch`);
        const record = JSON.parse(bytes);
        checkEvidence(record, name, version);
        const {api, proof} = verifySnapshot(record.inputs, record.files);
        if (!isDeepStrictEqual(api, record.api) || !isDeepStrictEqual(proof, record.proof))
            throw Error(`${file}: release evidence disagrees with captured inputs`);
        previous = version;
        entries.delete(file);
        return {record, file, bytes};
    });
    const docs = new Map();
    if (history.docs && releases.length) {
        const files = readdirSync(join(directory, "docs"));
        if (files.length !== Object.keys(history.docs).length) throw Error(`incomplete documentation for ${name}`);
        for (const file of files) {
            const bytes = read(join("docs", file));
            if (digest(bytes) !== history.docs[file]) throw Error(`${file}: documentation digest mismatch`);
            docs.set(file, bytes);
        }
        entries.delete("docs");
    }
    if (entries.size) throw Error(`stale history for ${name}: unlisted ${[...entries].join(", ")}`);
    if (releases.length) checkInventory(name, releases, docs);
    else if (history.docs) throw Error(`invalid release history for ${name}`);
    if (!read("history.json").equals(index)) throw Error(`stale history for ${name}`);
    return {releases, docs, head: digest(index)};
}

export function readHistory(store, name, root) {
    return loadHistory(store, name, root).releases.map(release => release.record);
}

export function stageRelease(store, stage, candidate, expectedPrevious, files) {
    const bytes = Buffer.from(JSON.stringify(candidate));
    if (verified.get(candidate)?.digest !== digest(bytes)) throw Error("missing or stale candidate verification");
    const {name, version} = candidate.api;
    const {releases: history, docs: published} = loadHistory(store, name, verified.get(candidate).root);
    const previous = history.at(-1)?.record ?? null;
    if (!isDeepStrictEqual(previous, expectedPrevious)) throw Error(`stale baseline for ${name}`);
    checkReleaseVersion(previous?.api.version, version);
    history.push({record: candidate, file: `${version}.json`, bytes});
    const directory = join(stage, name);
    mkdirSync(stage, {recursive: true});
    mkdirSync(directory);
    const releases = history.map(({file, bytes, record}) => {
        writeFileSync(join(directory, file), bytes, {flag: "wx"});
        return {version: record.api.version, sha256: digest(bytes)};
    });
    checkInventory(name, history, files);
    const docs = stageDocs(directory, files, published);
    writeFileSync(join(directory, "history.json"), JSON.stringify({schema_version: 1, name, releases, docs}), {flag: "wx"});
}

function stageDocs(directory, files, published) {
    const docs = {};
    mkdirSync(join(directory, "docs"));
    for (const [file, text] of files) {
        const bytes = file === "index.html" || file === "search.js" ? text : published.get(file) ?? text;
        writeFileSync(join(directory, "docs", local(file)), bytes, {flag: "wx"});
        docs[file] = digest(bytes);
    }
    for (const file of published.keys())
        if (!files.has(file)) throw Error(`missing published page: ${file}`);
    return docs;
}

export function releaseInputs(args, command) {
    const index = args.indexOf("--store");
    if (index < 0 || !args[index + 1] || args.length > 3 || args.some((arg, i) => i !== index && arg.startsWith("-")))
        throw Error(`usage: gilt package ${command} [PROJECT] --store DIR [--json]`);
    const [, store] = args.splice(index, 2);
    const candidate = verifyCandidate(args[0]);
    const {releases, head} = loadHistory(store, candidate.api.name, verified.get(candidate).root);
    const latest = releases.at(-1)?.record ?? null;
    return {candidate, latest, releases, head, store, project: args[0] ?? "."};
}

function approval({inputs, compiler, api}, head) {
    return digest(JSON.stringify({inputs, compiler, api, head}));
}

export function baseline(args, json) {
    const {candidate, latest, head} = releaseInputs(args, "baseline");
    const {name, version} = candidate.api;
    checkReleaseVersion(latest?.api.version, version);
    if (json) console.log(JSON.stringify({schema_version: 1, candidate, baseline: latest, approval: approval(candidate, head)}));
    else console.log(`${name} ${version}: verified candidate, ${latest ? `baseline ${latest.api.version}` : "first release"}`);
}

function authorize(directory, candidate, head) {
    const {name} = candidate.api;
    const file = join(directory, `${name}.publish`);
    const owner = statSync(directory);
    const grant = lstatSync(file, {throwIfNoEntry: false});
    const {root} = verified.get(candidate);
    if (directory === root || directory.startsWith(`${root}/`) || owner.uid !== process.getuid() ||
        owner.mode & 0o022 || !grant?.isFile() || grant.uid !== owner.uid || grant.mode & 0o022)
        throw Error(`unauthorized publication: expected a trusted store and publisher approval in ${file}`);
    if (readFileSync(file, "utf8").trim() !== approval(candidate, head))
        throw Error(`stale publisher approval for ${name}`);
}

function completeComparison(previous, candidate) {
    const report = compareReleases(previous, candidate);
    if (report.exit) throw Object.assign(Error("incomplete comparison"), {
        status: report.status, exit: report.exit, diagnostics: report.changes.filter(change => !change.bump)
            .map(({id, reason, expression, witness}) => ({field: id, message: reason, expression, witness}))
    });
    return report;
}

export async function publish(args, json) {
    const {releaseDocs, renderSite, validateDocumentation} = await import("./docs.mjs");
    const {candidate, latest, releases, head, store} = releaseInputs(args, "publish");
    const {name, version} = candidate.api;
    checkReleaseVersion(latest?.api.version, version);
    const directory = realpathSync(store);
    authorize(directory, candidate, head);
    const report = completeComparison(latest, candidate);
    if (!report.minimum_version) throw Error("unchanged package");
    if (version !== report.minimum_version) {
        try {
            checkReleaseVersion(report.minimum_version, version);
        } catch {
            throw Error(`expected at least ${report.minimum_version} for a ${report.bump} change`);
        }
    }
    const records = releaseDocs([...releases.map(item => item.record), candidate],
        (previous, next) => next === candidate ? report : completeComparison(previous, next));
    const diagnostics = validateDocumentation(records);
    if (diagnostics.length) throw Object.assign(Error("invalid documentation"), {diagnostics, status: "failed", exit: 1});
    const lock = openSync(directory, "r");
    const stdio = ["ignore", "pipe", "pipe", lock];
    try {
        const acquired = spawnSync("flock", ["-n", "3"], {stdio});
        if (acquired.error) throw acquired.error;
        if (acquired.status !== 0) throw Error(`release store busy: ${directory}`);
        const stage = mkdtempSync(join(directory, ".publish-"));
        try {
            stageRelease(directory, stage, candidate, latest, renderSite(records));
            const project = resolvePackage(verified.get(candidate).root);
            if (!isDeepStrictEqual(candidate.inputs, capture(project))) throw Error("package inputs changed during publication");
            if (loadHistory(directory, name, project.root).head !== head) throw Error(`stale history for ${name}`);
            authorize(directory, candidate, head);
            execFileSync("mv", ["--exchange", "--no-copy", "-T", join(stage, name), join(directory, name)], {stdio});
        } finally {
            rmSync(stage, {recursive: true, force: true});
        }
    } finally {
        closeSync(lock);
    }
    if (json) console.log(JSON.stringify({...report, status: "published"}));
    else console.log(`Published ${name} ${version}`);
}

export function withPackageVersion(text, version) {
    const path = [];
    let key, value;
    for (const token of text.matchAll(/"(?:\\.|[^"\\])*"\s*:?|[{}[\]]/g)) {
        const part = token[0];
        if (part.endsWith(":")) key = JSON.parse(part.slice(0, -1));
        else if (part === "{" || part === "[") path.push(key);
        else if (part === "}" || part === "]") path.pop();
        else if (path.length === 2 && path[1] === "package" && key === "version") {
            if (value) throw Error("ambiguous package.version in gilt.json");
            value = token;
        }
    }
    if (!value) throw Error("missing package.version in gilt.json");
    return text.slice(0, value.index) + JSON.stringify(version) + text.slice(value.index + value[0].trimEnd().length);
}

function content({inputs}) {
    return {...inputs, "gilt.json": withPackageVersion(inputs["gilt.json"], "")};
}

function minimumVersion(baseline, bump) {
    if (!baseline) return "1.0.0";
    const [major, minor, patch] = baseline.split(".").map(BigInt);
    if (bump === "major") return `${major + 1n}.0.0`;
    if (bump === "minor") return `${major}.${minor + 1n}.0`;
    if (bump === "patch") return `${major}.${minor}.${patch + 1n}`;
    return null;
}

function layout(api, type) {
    const shape = api.types[type];
    if (!shape) throw Error(`missing public layout: ${type}`);
    if (shape.kind !== "union") return shape;
    return {...shape, variants: shape.variants.map(([tag, payload]) =>
        [tag, payload && layout(api, payload)])};
}

function definition(api, entry, id) {
    if (!entry.dependencies.includes(id)) return null;
    const {file, start, end, ...helper} = api.definitions[id];
    return helper;
}

function declaration(record, entry) {
    return Buffer.from(record.inputs[entry.file]).subarray(entry.start, entry.end);
}

function relation(record, entry, side, args) {
    const type = record.api.types[entry.returns];
    if (![entry.returns, ...entry.parameters.map(([, t]) => t)].every(t =>
        ["integer", "bool"].includes(record.api.types[t].kind))) throw Error("unsupported non-scalar promise");
    const definitions = withPure(record.inputs[entry.file], pure => {
        const {functions} = JSON.parse(pure("contracts"));
        const index = Object.keys(functions).indexOf(entry.name);
        if (index < 0) throw Error(`missing function ${entry.name}`);
        return pure("promise", index);
    }).replace(/\bf\d+\b/g, `${side}_$&`).replace(/\bpromise\d+\b/, `${side}_promise`);
    return `${definitions}
        (define-fun ${side} () R (${side}_promise (num result) ${args.map(x => `(num ${x})`).join(" ")}))
        (define-fun ${side}_range () Bool (inRange result ${type.max ?? 1}))
        (define-fun ${side}_allows () Bool (and ${side}_range (safe ${side})))`;
}

function solve(query) {
    const run = spawnSync(process.env.GILT_Z3 || "z3", ["-in"], {
        input: query, encoding: "utf8", timeout: 10000, maxBuffer: 16777216
    });
    if (run.error?.code === "ETIMEDOUT" || run.status === 124) throw Error("comparison timeout");
    if (run.status !== 0) throw Error(`comparison failed: ${run.error?.message || run.stderr || run.stdout}`);
    return run.stdout.trim();
}

function counterexample(base, condition, variables) {
    const query = `${base}\n(assert ${condition})\n(check-sat)\n`;
    const answer = solve(query);
    if (answer === "unsat") return null;
    if (answer !== "sat") throw Error(`comparison incomplete: ${answer}`);
    const model = solve(`${query}(get-value (${variables.join(" ")}))`);
    const pair = /\((x\d+|result)\s+(\d+|\(- \d+\))\)/g;
    const values = [...model.matchAll(pair)];
    if (!/^sat\s+\(\s*\)$/.test(model.replace(pair, "")) || values.length !== variables.length ||
        values.some((match, i) => match[1] !== variables[i])) throw Error("missing comparison witness");
    const replay = values.map(([, name, value]) => `(assert (= ${name} ${value}))`).join("\n");
    if (solve(`${base}\n${replay}\n(assert ${condition})\n(check-sat)`) !== "sat")
        throw Error("could not confirm comparison witness");
    return values.map(([, , value]) => value.replace(/^\(- (\d+)\)$/, "-$1"));
}

function comparePromises(previous, candidate, id) {
    const old = previous.api.exports[id];
    const current = candidate.api.exports[id];
    const args = old.parameters.map((_, i) => `x${i}`);
    const variables = [...args, "result"];
    const base = [
        readFileSync(new URL("scalar.smt2", import.meta.url), "utf8"),
        ...variables.map(name => `(declare-const ${name} Int)`),
        `(define-fun relation ((domain Bool) (pre R) (r R) (post R)) R
            (mk (val r) (holds post) (safe post) (and domain (holds pre)) (=> domain (safe pre))))`,
        relation(previous, old, "old", args), relation(candidate, current, "new", args)
    ].join("\n");
    const entries = {old, new: current};
    const scalar = (type, value) => type === "bool" ? String(value === "1") : value;
    const inputs = (side, model) => Object.fromEntries(entries[side].parameters.map(([name, type], i) =>
        [name, scalar(type, model[i])]));
    for (const [revision, entry] of Object.entries(entries)) {
        const safety = {
            requires: `(not (given ${revision}))`,
            ensures: `(and (admitted ${revision}) ${revision}_range (not (defined ${revision})))`
        };
        for (const [clause, condition] of Object.entries(safety)) {
            const model = counterexample(base, condition, variables);
            if (!model) continue;
            const witness = {kind: "unsafe_contract", revision, clause, inputs: inputs(revision, model)};
            if (clause === "ensures") witness.result = scalar(entry.returns, model.at(-1));
            return {bump: null, reason: `unsafe contract expression in ${revision} ${clause}`,
                expression: entry[clause].join("; "), witness};
        }
    }
    for (const [from, to, bump] of [["old", "new", "major"], ["new", "old", "minor"]]) {
        const values = counterexample(base, `(and (admitted ${from}) (not (admitted ${to})))`, variables);
        if (values) {
            return {bump, reason: from === "old" ? "previously valid input rejected" : "additional input accepted",
                witness: {kind: "input", allowed_by: from, inputs: inputs(from, values)}};
        }
        const result = counterexample(base,
            `(and (admitted old) (admitted new) ${to}_allows (not ${from}_allows))`, variables);
        if (result) {
            return {bump, reason: from === "old" ? "weaker result guarantee" : "stronger result guarantee",
                witness: {kind: "allowed_result", allowed_by: to, inputs: inputs(to, result),
                    result: scalar(entries[to].returns, result.at(-1))}};
        }
    }
    return {bump: "patch", reason: "equivalent promises"};
}

function compareExport(previous, candidate, id) {
    const before = previous.api;
    const after = candidate.api;
    const old = before.exports[id];
    const current = after.exports[id];
    if (!old) return {bump: "minor", reason: "export added"};
    if (!current) return {bump: "major", reason: "export removed"};
    if (old.parameters.length !== current.parameters.length)
        return {bump: "major", reason: "parameter count changed"};
    const types = entry => [...entry.parameters.map(([, type]) => type), entry.returns];
    const next = types(current);
    let rangeChanged = false;
    for (const [i, type] of types(old).entries()) {
        const left = layout(before, type);
        const right = layout(after, next[i]);
        if (left.kind === "union" || right.kind === "union") {
            if (type !== next[i] || !isDeepStrictEqual(left, right))
                return {bump: "major", reason: `public layout changed: ${type} to ${next[i]}`};
        } else if (type !== next[i] || left.kind !== right.kind) {
            return {bump: "major", reason: `signature changed: ${type} to ${next[i]}`};
        } else if (!isDeepStrictEqual(left, right)) {
            rangeChanged = true;
        }
    }
    const dependencies = new Set([...old.dependencies, ...current.dependencies]);
    const helpers = [...dependencies].filter(name =>
        !isDeepStrictEqual(definition(before, old, name), definition(after, current, name)));
    const clauses = ["parameters", "returns", "requires", "ensures"];
    if (helpers.length || rangeChanged || clauses.some(key => !isDeepStrictEqual(old[key], current[key]))) {
        let change;
        try {
            change = comparePromises(previous, candidate, id);
        } catch (error) {
            change = {bump: null, reason: error.message};
        }
        if (helpers.length) change.reason += `; contract helpers changed: ${helpers.join(", ")}`;
        return change;
    }
    if (!declaration(previous, old).equals(declaration(candidate, current)))
        return {bump: "patch", reason: "declaration changed with the same promise"};
    if (description(Buffer.from(previous.inputs[old.file]), old.start) !==
        description(Buffer.from(candidate.inputs[current.file]), current.start))
        return {bump: "patch", reason: "public documentation changed"};
}

export function compareReleases(previous, candidate) {
    const {name, version} = candidate.api;
    const baseline = previous?.api.version ?? null;
    const unchanged = previous && isDeepStrictEqual(content(previous), content(candidate));
    const changes = [];
    if (previous) {
        const ids = new Set([...Object.keys(previous.api.exports), ...Object.keys(candidate.api.exports)]);
        for (const id of [...ids].sort()) {
            const change = compareExport(previous, candidate, id);
            if (change) changes.push({id, old: previous.api.exports[id] ?? null,
                new: candidate.api.exports[id] ?? null, ...change});
        }
    }
    const incomplete = changes.some(change => change.bump === null);
    const bump = ["major", "minor", "patch"].find(rank => changes.some(change => change.bump === rank))
        ?? (incomplete ? null : !previous ? "initial" : unchanged ? "unchanged" : "patch");
    const minimum_version = incomplete ? null : minimumVersion(baseline, bump);
    return {schema_version: 1, name, version, baseline, bump, minimum_version, changes,
        status: incomplete ? "incomplete" : "complete", exit: incomplete ? 3 : 0};
}

function updateVersion(candidate, version) {
    const {root} = verified.get(candidate);
    const original = candidate.inputs["gilt.json"];
    const file = join(root, "gilt.json");
    const updated = withPackageVersion(original, version);
    const temporary = join(root, `.gilt.json.${randomUUID()}`);
    const fd = openSync(temporary, "wx", 0o600);
    try {
        try {
            writeFileSync(fd, updated);
            fchmodSync(fd, statSync(file).mode & 0o777);
            fsyncSync(fd);
        } finally {
            closeSync(fd);
        }
        if (realpathSync(file) !== file || !readFileSync(file).equals(Buffer.from(original)))
            throw Error("gilt.json changed during verification");
        renameSync(temporary, file);
    } catch (error) {
        rmSync(temporary, {force: true});
        throw error;
    }
}

export function comparePackage(command, args, json) {
    const {candidate, latest} = releaseInputs(args, command);
    const report = compareReleases(latest, candidate);
    if (command === "bump") {
        report.updated = false;
        if (!report.exit && report.minimum_version && report.version !== report.minimum_version) {
            updateVersion(candidate, report.minimum_version);
            report.version = report.minimum_version;
            report.updated = true;
        }
    }
    if (json) console.log(JSON.stringify(report));
    else {
        const result = report.exit ? `incomplete, known bump: ${report.bump ?? "none"}` :
            [report.bump, report.minimum_version].filter(Boolean).join(" ");
        console.log(`${report.name}: baseline ${report.baseline ?? "none"}, ${result}`);
        if (command === "bump")
            console.log(`gilt.json: package.version ${report.updated ? "set to" : "remains"} ${report.version}`);
        for (const change of report.changes) {
            console.log(`${change.id}: ${change.reason} (${change.bump ?? "incomplete"})`);
            for (const side of ["old", "new"]) {
                const entry = change[side];
                if (entry) showPromise(entry, `  ${side} ${entry.file}:${entry.start}..${entry.end} `);
            }
            if (change.witness) console.log(`  ${showWitness(change.witness)}`);
        }
    }
    process.exitCode = report.exit;
}

function checkCaller(record, file, caller, trusted, lockedCalls) {
    const removed = lockedCalls?.filter(call => !Object.hasOwn(record.api.exports, call.callee));
    if (removed?.length) return {status: "failed", calls: lockedCalls,
        diagnostics: removed.map(({caller, callee}) => ({source: file, message: `${caller}: ${callee} is not exported`}))};
    const root = mkdtempSync(join(tmpdir(), "gilt-consumer-"));
    try {
        if (record.files.length !== 1) throw Error("expected a single dependency module");
        const dependency = record.inputs[record.files[0]];
        const prefix = dependency + "\n";
        const source = prefix + caller;
        const baseline = prefix + trusted;
        writeFileSync(join(root, "dependency.gilt"), dependency);
        writeFileSync(join(root, "caller.gilt"), caller);
        writeFileSync(join(root, "modules.json"), '[{"file":"dependency.gilt"},{"file":"caller.gilt","imports":[0]}]');
        const check = spawnSync(driver, ["workspace", "modules.json"], {cwd: root, input: "", encoding: "utf8"});
        if (!check.stdout) throw Error(check.error?.message || check.stderr || "workspace check incomplete");
        const workspace = JSON.parse(check.stdout);
        if (lockedCalls && check.status === 1 && workspace.checked === 2 && !workspace.errors[0] && workspace.errors[1])
            return {status: "failed", calls: lockedCalls, diagnostics: [{source: file, message: workspace.errors[1]}]};
        if (check.status !== 0 || !workspace.typechecked || workspace.checked !== 2)
            throw Error(`workspace type check failed: ${JSON.stringify(workspace.errors)}`);
        writeFileSync(join(root, "source.gilt"), source);
        writeFileSync(join(root, "baseline.gilt"), baseline);
        const {entries} = readModule(root, "source.gilt", "consumer");
        const offset = Buffer.byteLength(prefix);
        const calls = [];
        for (const entry of entries.values()) {
            if (entry.start < offset) continue;
            if (entry.contractCalls.length) throw Error(`${entry.name}: unsupported calls in consumer requirements`);
            for (const name of new Set(entry.calls)) {
                if (entries.get(name).start >= offset) continue;
                const target = Object.values(record.api.exports).find(item => item.name === name);
                if (!target) throw Error(`${entry.name}: ${name} is not exported`);
                calls.push({file, caller: entry.name, callee: target.id});
            }
        }
        if (!calls.length) throw Error(`${file}: no resolved calls to package exports`);
        const run = spawnSync(driver, ["prove", "source.gilt", "--baseline", "baseline.gilt", "--json"],
            {cwd: root, encoding: "utf8", maxBuffer: 16777216});
        if (!run.stdout) throw Error(run.stderr || "consumer proof incomplete");
        const proof = JSON.parse(run.stdout);
        const locate = issue => issue.start >= offset ?
            {...issue, source: file, start: issue.start - offset, end: issue.end - offset} : issue;
        const diagnostics = proof.diagnostics.map(locate);
        const functions = proof.functions ?? [];
        const complete = proof.proof_mode === "inline" && proof.source_sha256 === digest(source) &&
            proof.baseline_sha256 === digest(baseline) && functions.length === entries.size &&
            [...entries.keys()].every(name => functions.some(fn => fn.name === name && fn.status === "verified" &&
                fn.non_vacuity === "sat" && fn.counterexample_query === "unsat"));
        let passed = run.status === 0 && proof.status === "passed" && complete;
        if (passed) {
            const modular = spawnSync(driver, ["prove", "source.gilt", "--modular", "--json"],
                {cwd: root, encoding: "utf8", maxBuffer: 16777216});
            if (!modular.stdout) throw Error(modular.stderr || "modular proof incomplete");
            const result = JSON.parse(modular.stdout);
            passed = modular.status === 0 && result.status === "passed" && result.proof_mode === "modular" &&
                result.solver_checks === entries.size * 2;
            diagnostics.push(...result.diagnostics.map(locate));
        }
        const failed = run.status === 1 && (functions.some(fn => fn.counterexample_replayed) ||
            diagnostics.some(issue => issue.source === file && issue.message.startsWith("failed test: ")));
        return {status: passed ? "passed" : failed ? "failed" : "incomplete", calls, diagnostics,
            tests_passed: proof.tests_passed};
    } finally {
        rmSync(root, {recursive: true, force: true});
    }
}

export function consumer(args, json) {
    function option(flag) {
        const i = args.indexOf(flag);
        if (i < 0 || !args[i + 1] || args[i + 1].startsWith("-")) throw Error(`expected ${flag} VALUE`);
        return args.splice(i, 2)[1];
    }
    const workspace = realpathSync(option("--workspace"));
    const version = option("--locked");
    const supplied = option("--baseline");
    if (supplied.endsWith(".proof")) throw Error(`rename ${supplied} to use the .gilt extension`);
    const baseline = realpathSync(supplied);
    const store = option("--store");
    if (args.length > 1 || args[0]?.startsWith("-")) throw Error("expected one proposed package");
    const candidate = verifyCandidate(args[0]);
    const history = readHistory(store, candidate.api.name, verified.get(candidate).root);
    const locked = history.find(row => row.api.version === version);
    if (!locked) throw Error(`missing locked release ${version}`);
    checkReleaseVersion(version, candidate.api.version);
    const report = {schema_version: 1, workspace, package: compareReleases(history.at(-1), candidate),
        status: "incomplete", exit: 3, calls: [], locked: null, proposed: null};
    try {
        const modules = JSON.parse(readFileSync(workspace));
        const dependency = modules[0]?.file, file = modules[1]?.file;
        if (!isDeepStrictEqual(modules, [{file: dependency}, {file, imports: [0]}]))
            throw Error("expected one locked module and one direct consumer");
        for (const path of [dependency, file, baseline]) {
            if (path.endsWith(".proof")) throw Error(`rename ${path} to use the .gilt extension`);
            if (!path.endsWith(".gilt")) throw Error(`expected a .gilt source: ${path}`);
        }
        const root = dirname(workspace);
        const inputs = readInputs(root, [dependency, file]);
        if (locked.files.length !== 1 || inputs[dependency] !== locked.inputs[locked.files[0]])
            throw Error(`${dependency}: expected the exact locked module for ${version}`);
        const app = statSync(join(root, file)), requirements = statSync(baseline);
        if (app.dev === requirements.dev && app.ino === requirements.ino)
            throw Error("supply a separate trusted caller baseline");
        const name = basename(baseline);
        const caller = inputs[file], trusted = readInputs(dirname(baseline), [name])[name];
        report.scope = {file, version, proof_modes: ["inline", "modular"],
            source_sha256: digest(caller), baseline_sha256: digest(trusted)};
        report.locked = checkCaller(locked, file, caller, trusted);
        report.calls = report.locked.calls;
        if (report.locked.status === "failed") {
            report.status = "existing_failure";
            report.exit = 1;
        }
        report.proposed = checkCaller(candidate, file, caller, trusted, report.calls);
        if (!isDeepStrictEqual(report.calls, report.proposed.calls)) throw Error("resolved package calls changed");
        if (!report.package.exit && report.locked.status === "passed" && report.proposed.status !== "incomplete") {
            report.status = report.proposed.status === "failed" ? "upgrade_failure" : "passed";
            report.exit = report.status === "passed" ? 0 : 1;
        }
    } catch (error) {
        report.reason = error.message;
    }
    if (json) console.log(JSON.stringify(report));
    else {
        console.log(`${report.package.name}: package ${report.package.bump ?? "incomplete"}`);
        console.log(`${workspace}: ${report.status} (inline and modular checks)`);
        for (const call of report.calls) console.log(`${call.file}: ${call.caller} calls ${call.callee}`);
        for (const side of ["locked", "proposed"]) {
            const result = report[side];
            console.log(`${side}: ${result?.status ?? "unchecked"}`);
            for (const issue of result?.diagnostics ?? [])
                console.log(`${issue.source}: ${issue.message} ${issue.expression ?? ""} ${JSON.stringify(issue.counterexample ?? {})}`);
        }
        if (report.reason) console.log(report.reason);
    }
    process.exitCode = report.exit;
}
