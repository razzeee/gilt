const assert = require("node:assert/strict");
const {spawn} = require("node:child_process");
const {once} = require("node:events");
const {appendFileSync, mkdtempSync, readFileSync, rmSync, writeFileSync} = require("node:fs");
const {tmpdir} = require("node:os");
const {join} = require("node:path");
const {createInterface} = require("node:readline");

async function serve(directory) {
    const child = spawn(process.execPath, [join(directory, "server.mjs"), "0"],
        {stdio: ["ignore", "pipe", "inherit"]});
    const closed = once(child, "close");
    const close = async () => {
        child.kill();
        await closed;
    };
    try {
        const lines = createInterface({input: child.stdout});
        const {value: base} = await lines[Symbol.asyncIterator]().next();
        assert.match(base, /^http:\/\/127\.0\.0\.1:\d+\/$/);
        return {base, close};
    } catch (error) {
        await close();
        throw error;
    }
}

async function browserCheck(check) {
    const {chromium} = require("playwright-core");
    const root = mkdtempSync(join(tmpdir(), "gilt-web-"));
    let browser;
    try {
        browser = await chromium.launch({executablePath: process.env.CHROMIUM});
        await check(process.argv[2], root, browser);
    } finally {
        await browser?.close();
        rmSync(root, {recursive: true, force: true});
    }
}

async function liveStatus(cdp, text) {
    const {nodes} = await cdp.send("Accessibility.getFullAXTree");
    const byId = new Map(nodes.map(node => [node.nodeId, node]));
    assert(nodes.some(node => !node.ignored && node.role.value === "status"
        && node.properties.some(p => p.name === "live" && p.value.value === "polite")
        && node.childIds.some(id => byId.get(id)?.name?.value === text)),
        `Missing live status: ${text}`);
}

function addDetails(project) {
    const baseline = join(project, "contracts.json");
    const contracts = JSON.parse(readFileSync(baseline));
    const additions = [
        ["column_info", "u8", "8"],
        ["row_info__header", "u8", "4"],
        ["text_info__header__edition", "u8", "12"],
        ["notice_info__available", "bool", "true"],
        ["request_search", "bool", "(message == 2)", [["message", "u8"], ["retry", "bool"]]],
    ];
    for (const [name, returns, expected, extra = []] of additions) {
        const parameters = [["state", "u8"], ...extra];
        const ensures = [`(result == ${expected})`];
        contracts["src/main.gilt"].functions[name] = {parameters, returns, requires: [], ensures};
    }
    appendFileSync(join(project, "src/main.gilt"), "\n" + readFileSync(join(__dirname, "details.gilt")));
    writeFileSync(baseline, JSON.stringify(contracts));
}

module.exports = {serve, browserCheck, liveStatus, addDetails};
