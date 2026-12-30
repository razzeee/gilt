const assert = require("node:assert/strict");
const {spawn} = require("node:child_process");
const {once} = require("node:events");
const {mkdtempSync, rmSync} = require("node:fs");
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

module.exports = {serve, browserCheck, liveStatus};
