const assert = require("node:assert/strict");
const {execFileSync} = require("node:child_process");
const {once} = require("node:events");
const {cpSync, mkdtempSync, readFileSync, rmSync, writeFileSync} = require("node:fs");
const {createServer} = require("node:http");
const {tmpdir} = require("node:os");
const {join} = require("node:path");
const {chromium} = require("playwright-core");

async function check(compiler) {
    const root = mkdtempSync(join(tmpdir(), "live-"));
    const project = join(root, "catalog");
    const site = join(root, "web");
    const pending = new Map();
    const requests = [];
    const server = createServer((request, response) => {
        const url = new URL(request.url, "http://localhost");
        if (url.pathname === "/search") {
            const query = url.searchParams.get("query");
            requests.push(query);
            pending.get(query).resolve(response);
            return;
        }
        const asset = url.pathname === "/" ? "/index.html" : url.pathname;
        if (!["/index.html", "/style.css", "/start.mjs", "/application.mjs"].includes(asset))
            return response.writeHead(404).end();
        response.setHeader("Content-Type", asset.endsWith(".mjs") ? "text/javascript" :
            asset.endsWith(".css") ? "text/css" : "text/html");
        response.end(readFileSync(join(site, asset)));
    });
    let browser;
    try {
        server.listen(0, "127.0.0.1");
        await once(server, "listening");
        const url = `http://127.0.0.1:${server.address().port}`;
        cpSync(join(__dirname, "../examples/catalog"), project, {recursive: true});
        const path = join(project, "results.json");
        const data = JSON.parse(readFileSync(path));
        data.service = {url: `${url}/search`, maxBytes: 512, maxRows: 2, timeoutMs: 5000};
        writeFileSync(path, JSON.stringify(data));
        execFileSync(compiler, ["build", project, "--target", "web", "--out", site], {stdio: "inherit"});
        browser = await chromium.launch({executablePath: process.env.CHROMIUM});
        const page = await browser.newPage({viewport: {width: 320, height: 360}});
        page.setDefaultTimeout(4000);
        const errors = [];
        page.on("pageerror", error => errors.push(error.message));
        await page.goto(url);
        const field = page.getByRole("textbox", {name: "Query"});
        const compact = page.getByRole("switch", {name: "Compact view"});
        const status = page.getByRole("status", {name: "Results"});
        const links = page.getByRole("list", {name: "Results"}).getByRole("link");
        async function submit(query, click = false) {
            const reply = Promise.withResolvers();
            pending.set(query, reply);
            await field.fill(query);
            const sent = page.waitForRequest(request => new URL(request.url()).searchParams.get("query") === query);
            if (click) await page.getByRole("button", {name: "Search"}).click();
            else await field.press("Enter");
            await sent;
            assert((await status.innerText()).startsWith(`Searching for ${query}.`));
            return reply.promise;
        }
        async function finish(reply, body) {
            const done = page.waitForEvent("requestfinished", request => request.url().startsWith(`${url}/search?`));
            reply.end(JSON.stringify(body));
            await done;
            await page.evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve))));
        }
        const row = {id: "18446744073709551615", title: "<b> & 東京 \\u0000 \\\\u0000", href: "https://example.org/"};
        const first = await submit("first");
        async function aborted(response) {
            if (!response.destroyed)
                await once(response, "close", {signal: AbortSignal.timeout(2000)});
            assert(!response.writableEnded);
        }
        const term = "東京 & e\u0301";
        const second = await submit(term, true);
        await aborted(first);
        await compact.press("Space");
        await finish(second, {rows: [row]});
        assert(await compact.isChecked());
        assert.equal(await page.evaluate(() => localStorage.getItem("gilt:catalog:compact_view")), "1");
        assert.equal(await status.innerText(), `Books matching ${term}`);
        first.end('{"rows":[]}');
        const slow = await submit("slow");
        const cancel = page.getByRole("button", {name: "Cancel"});
        await cancel.press("Space");
        await aborted(slow);
        slow.writeHead(500).end();
        assert(await cancel.isHidden());
        assert.equal(await status.innerText(), `Books matching ${term}`);
        assert(await field.evaluate(node => node === document.activeElement));
        assert.deepEqual(await links.allTextContents(), [row.title]);
        await finish(await submit("invalid"), {rows: [{...row, title: "prefix\\\0suffix"}]});
        assert.equal(await status.innerText(), `Could not load books for invalid. Try again. Books matching ${term}`);
        assert.deepEqual(await links.allTextContents(), [row.title]);
        const old = await submit("old");
        const latest = await submit("missing");
        await aborted(old);
        old.end('{"rows":[null]}');
        assert.equal(await status.innerText(), `Searching for missing. Books matching ${term}`);
        assert.deepEqual(await links.allTextContents(), [row.title]);
        await finish(latest, {rows: []});
        assert.equal(await status.innerText(), "No books match missing.");
        assert.equal(await links.count(), 0);
        await page.goto(url);
        assert(await compact.isChecked());
        const previous = await submit("previous");
        await page.goBack();
        assert(await compact.isChecked());
        await page.getByText("Enter a title or leave it blank to see all books.").waitFor();
        await aborted(previous);
        previous.end(JSON.stringify({rows: [row]}));
        assert.equal(await status.innerText(), "Enter a title or leave it blank to see all books.");
        assert.equal(await links.count(), 0);
        const leaving = await submit("leaving");
        await page.goto(url);
        await aborted(leaving);
        leaving.writeHead(500).end();
        await finish(await submit("again"), {rows: [row]});
        assert.deepEqual(requests, ["first", term, "slow", "invalid", "old", "missing", "previous", "leaving", "again"]);
        await page.goto(url);
        await page.evaluate(() => {
            window.deliveries = [];
            window.deadlines = new Set();
            const schedule = window.setTimeout;
            const clear = window.clearTimeout;
            window.setTimeout = (fn, delay, ...args) => {
                const id = schedule(fn, delay, ...args);
                if (delay === 5000) deadlines.add(id);
                return id;
            };
            window.clearTimeout = id => {
                deadlines.delete(id);
                clear(id);
            };
            window.fetch = () => new Promise((resolve, reject) => {
                deliveries.push(success => success ?
                    resolve(Response.json({rows: []})) : reject(Error("late failure")));
            });
        });
        for (const query of ["cancel", "success", "failure", "current"]) {
            await field.fill(query);
            await field.press("Enter");
            assert.equal(await page.evaluate(() => deadlines.size), 1);
            if (query === "cancel") await cancel.click();
            if (query !== "current") {
                await page.goBack();
                assert.equal(await page.evaluate(() => deadlines.size), 0);
            }
        }
        await page.evaluate(async () => {
            deliveries[0](true);
            deliveries[1](true);
            deliveries[2](false);
            await new Promise(resolve => requestAnimationFrame(resolve));
        });
        assert.equal(await status.innerText(), "Searching for current.");
        assert.equal(await links.count(), 0);
        await page.evaluate(() => deliveries[3](true));
        await page.getByText("No books match current.").waitFor();
        assert.equal(await page.evaluate(() => deadlines.size), 0);
        assert.deepEqual(errors, []);
    } finally {
        await browser?.close();
        server.close();
        server.closeAllConnections();
        rmSync(root, {recursive: true, force: true});
    }
}

check(process.argv[2]).catch(error => {
    console.error(error);
    process.exitCode = 1;
});
