const assert = require("node:assert/strict");
const {execFileSync, spawn} = require("node:child_process");
const {once} = require("node:events");
const {cpSync, mkdtempSync, readFileSync, rmSync, writeFileSync} = require("node:fs");
const {createServer} = require("node:http");
const {tmpdir} = require("node:os");
const {join} = require("node:path");
const {createInterface} = require("node:readline");
const {chromium} = require("playwright-core");

async function check(compiler) {
    const root = mkdtempSync(join(tmpdir(), "resume-"));
    const project = join(root, "catalog");
    const site = join(root, "site");
    const requests = [];
    const upstream = createServer((request, response) => {
        const query = new URL(request.url, "http://localhost").searchParams.get("query");
        requests.push(query);
        response.setHeader("Access-Control-Allow-Origin", "*");
        if (query === "offline") return response.writeHead(503).end();
        if (query === "slow") return response.write('{"rows":');
        const row = {id: "18446744073709551615", title: `${query} gardens`, href: "https://example.org/"};
        response.end(JSON.stringify({rows: [row]}));
    });
    let browser, server;
    try {
        upstream.listen(0, "127.0.0.1");
        await once(upstream, "listening");
        cpSync(join(__dirname, "../examples/catalog"), project, {recursive: true});
        const path = join(project, "results.json");
        const data = JSON.parse(readFileSync(path));
        data.service = {url: `http://127.0.0.1:${upstream.address().port}/search`,
            maxBytes: 512, maxRows: 2, timeoutMs: 5000};
        writeFileSync(path, JSON.stringify(data));
        execFileSync(compiler, ["build", project, "--target", "server", "--out", site]);
        server = spawn(process.execPath, [join(site, "server.mjs"), "0"], {stdio: ["ignore", "pipe", "inherit"]});
        const lines = createInterface({input: server.stdout});
        const {value: base} = await lines[Symbol.asyncIterator]().next();
        browser = await chromium.launch({executablePath: process.env.CHROMIUM});
        const page = await browser.newPage({viewport: {width: 320, height: 480}});
        page.setDefaultTimeout(4000);
        const errors = [];
        const visits = [];
        page.on("request", request => {
            if (request.isNavigationRequest()) visits.push(request.url());
        });
        page.on("pageerror", error => errors.push(error.message));
        const startup = Promise.withResolvers();
        await page.route("**/start.mjs", async route => {
            await startup.promise;
            await route.continue();
        });
        await page.goto(base + "?q=Tokyo", {waitUntil: "commit"});
        const field = page.getByRole("textbox", {name: "Query"});
        const result = page.getByRole("link", {name: "Tokyo gardens"});
        const original = await result.elementHandle();
        await field.fill("Paris");
        await field.selectText();
        startup.resolve();
        await page.waitForLoadState();
        await page.getByRole("switch", {name: "Compact view"}).waitFor();
        assert.deepEqual(await field.evaluate(node =>
            [node === document.activeElement, node.value, node.selectionStart, node.selectionEnd]),
            [true, "Paris", 0, 5]);
        assert(await original.evaluate(node => node.isConnected));
        assert.deepEqual(requests, ["Tokyo"]);
        await field.press("Enter");
        const paris = page.getByRole("link", {name: "Paris gardens"});
        await paris.waitFor();
        await page.goBack();
        await result.waitFor();
        await page.goForward();
        await paris.waitFor();
        assert.deepEqual(visits, [base + "?q=Tokyo"]);
        await page.reload();
        await field.fill("slow");
        const slow = page.waitForResponse(`${data.service.url}?query=slow`);
        await page.getByRole("button", {name: "Search"}).click();
        await page.getByText("Searching for slow. Books matching Paris").waitFor();
        await slow;
        await page.getByRole("button", {name: "Cancel"}).click();
        await paris.waitFor();
        assert.deepEqual(requests, ["Tokyo", "Paris", "Tokyo", "Paris", "Paris", "slow"]);
        await page.goto(base + "?q=offline");
        await field.fill("Berlin");
        const retry = page.getByRole("button", {name: "Retry"});
        await retry.click();
        await retry.waitFor();
        assert.equal(await field.inputValue(), "Berlin");
        assert.deepEqual(requests.slice(6), ["offline", "offline"]);
        await page.goto(base);
        await field.fill("Rome");
        await field.press("Enter");
        await page.getByRole("link", {name: "Rome gardens"}).waitFor();
        await page.goBack();
        await page.getByText("Enter a title or leave it blank to see all books.").waitFor();
        await field.fill("Oslo");
        await field.press("Enter");
        await page.getByRole("link", {name: "Oslo gardens"}).waitFor();
        assert.deepEqual(requests.slice(8), ["Rome", "Oslo"]);
        const other = join(root, "other");
        execFileSync(compiler, ["build", join(__dirname, "../examples/catalog"),
            "--target", "server", "--out", other]);
        await page.route("**/start.mjs", route => route.fulfill({
            path: join(other, "start.mjs"), contentType: "text/javascript",
        }));
        await page.goto(base + "?q=Tokyo");
        await page.getByRole("alert").filter({hasText: "different versions"}).waitFor();
        await result.waitFor();
        await field.fill("London");
        const navigation = page.waitForEvent("response", response => response.request().isNavigationRequest());
        await field.press("Enter");
        assert.equal((await navigation).url(), base + "?q=London");
        await page.getByRole("link", {name: "London gardens"}).waitFor();
        assert.deepEqual(requests.slice(10), ["Tokyo", "London"]);
        assert.deepEqual(errors, []);
    } finally {
        await browser?.close();
        server?.kill();
        upstream.close();
        upstream.closeAllConnections();
        rmSync(root, {recursive: true, force: true});
    }
}

check(process.argv[2]).catch(error => {
    console.error(error);
    process.exitCode = 1;
});
