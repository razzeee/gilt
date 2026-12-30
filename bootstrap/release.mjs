import {execFileSync, spawnSync} from "node:child_process";
import {createHash} from "node:crypto";
import {existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, realpathSync, rmSync, writeFileSync} from "node:fs";
import {tmpdir} from "node:os";
import {dirname, isAbsolute, join, normalize} from "node:path";
import {fileURLToPath} from "node:url";
import {isDeepStrictEqual} from "node:util";
import {resolvePackage} from "./package.mjs";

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
        const diagnostics = report.results.filter(row => ["failed", "error", "incomplete"].includes(row.status))
            .map(row => ({file: row.id, code: row.code ?? row.phase, message: row.detail ?? `${row.phase} ${row.status}`,
                ...row.diagnostic}));
        throw Object.assign(Error("candidate verification failed"), {diagnostics, exit: run.status, status: report.status});
    }
    return report;
}

export function verifyCandidate(path) {
    const project = resolvePackage(path);
    const inputs = capture(project);
    const root = mkdtempSync(join(tmpdir(), "gilt-release-"));
    try {
        for (const dir of project.manifest.sources) {
            if (!project.files.includes(dir)) mkdirSync(join(root, dir), {recursive: true});
        }
        for (const [file, text] of Object.entries(inputs)) {
            const target = join(root, file);
            mkdirSync(dirname(target), {recursive: true});
            writeFileSync(target, text);
        }
        const {api, files} = resolvePackage(root);
        if (!isDeepStrictEqual(project.files, files)) throw Error("project changed during capture");
        const proof = verify(root);
        const compiler = execFileSync(driver, ["--version"], {encoding: "utf8"}).trim();
        const record = {schema_version: 1, api, inputs, files, compiler, proof};
        checkEvidence(record, api.name, api.version);
        verified.set(record, digest(JSON.stringify(record)));
        return record;
    } finally {
        rmSync(root, {recursive: true, force: true});
    }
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

function loadHistory(store, name) {
    const directory = join(realpathSync(store), local(name));
    const read = file => {
        const path = join(directory, file);
        if (realpathSync(path) !== path) throw Error(`linked release evidence: ${path}`);
        return readFileSync(path);
    };
    const index = read("history.json");
    const history = JSON.parse(index);
    if (history?.schema_version !== 1 || history.name !== name || !Array.isArray(history.releases) ||
        Object.keys(history).length !== 3)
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
        previous = version;
        entries.delete(file);
        return {record, file, bytes};
    });
    if (entries.size) throw Error(`stale history for ${name}: unlisted ${[...entries].join(", ")}`);
    if (!read("history.json").equals(index)) throw Error(`stale history for ${name}`);
    return releases;
}

export function readHistory(store, name) {
    return loadHistory(store, name).map(release => release.record);
}

export function stageRelease(store, stage, candidate, expectedPrevious) {
    const bytes = Buffer.from(JSON.stringify(candidate));
    if (verified.get(candidate) !== digest(bytes)) throw Error("missing or stale candidate verification");
    const {name, version} = candidate.api;
    const history = loadHistory(store, name);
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
    writeFileSync(join(directory, "history.json"), JSON.stringify({schema_version: 1, name, releases}), {flag: "wx"});
}

export function baseline(args, json) {
    const index = args.indexOf("--store");
    if (index < 0 || !args[index + 1] || args.length > 3 || args.some(arg => arg !== "--store" && arg.startsWith("-")))
        throw Error("usage: gilt package baseline [PROJECT] --store DIR [--json]");
    const [, store] = args.splice(index, 2);
    const candidate = verifyCandidate(args[0]);
    const {name, version} = candidate.api;
    const latest = readHistory(store, name).at(-1) ?? null;
    checkReleaseVersion(latest?.api.version, version);
    if (json) console.log(JSON.stringify({schema_version: 1, candidate, baseline: latest}));
    else console.log(`${name} ${version}: verified candidate, ${latest ? `baseline ${latest.api.version}` : "first release"}`);
}
