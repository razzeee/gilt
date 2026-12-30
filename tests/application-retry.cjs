const assert = require("node:assert/strict");
const {execFileSync} = require("node:child_process");
const {cpSync, mkdtempSync, readFileSync, rmSync, writeFileSync} = require("node:fs");
const {tmpdir} = require("node:os");
const {join} = require("node:path");
const {chromium} = require("playwright-core");

async function check(compiler) {
    const root = mkdtempSync(join(tmpdir(), "retry-"));
    let browser;
    try {
        const project = join(root, "catalog");
        const site = join(root, "web");
        cpSync(join(__dirname, "../examples/catalog"), project, {recursive: true});
        const path = join(project, "results.json");
        const data = JSON.parse(readFileSync(path));
        const url = "http://127.0.0.1:18882";
        data.service = {url: `${url}/search`, maxBytes: 512, maxRows: 2, timeoutMs: 5000};
        writeFileSync(path, JSON.stringify(data));
        execFileSync(compiler, ["build", project, "--target", "web", "--out", site], {stdio: "inherit"});
        browser = await chromium.launch({executablePath: process.env.CHROMIUM});
        const page = await browser.newPage({viewport: {width: 320, height: 480}});
        page.setDefaultTimeout(3000);
        const requests = [];
        let pending;
        await page.route("**/*", route => {
            const request = new URL(route.request().url());
            if (request.pathname === "/search") {
                requests.push(request.searchParams.get("query"));
                pending.resolve(route);
                return;
            }
            const asset = request.pathname === "/" ? "/index.html" : request.pathname;
            if (!["/index.html", "/style.css", "/start.mjs", "/application.mjs"].includes(asset))
                return route.fulfill({status: 404});
            return route.fulfill({path: join(site, asset)});
        });
        await page.clock.install();
        await page.goto(url);
        const field = page.getByRole("textbox", {name: "Query"});
        const retry = page.getByRole("button", {name: "Retry", exact: true});
        const status = page.getByRole("status", {name: "Results"});
        const links = page.getByRole("list", {name: "Results"}).getByRole("link");
        async function search(query, action) {
            pending = Promise.withResolvers();
            if (action) await action();
            else {
                await field.fill(query);
                await field.press("Enter");
            }
            await status.filter({hasText: `Searching for ${query}.`}).waitFor();
            const timer = setTimeout(() => pending.reject(Error(`No request for ${query}`)), 3000);
            return pending.promise.finally(() => clearTimeout(timer));
        }
        const row = {id: "1", title: "Alice", href: "https://example.org/"};
        const first = await search("first");
        await first.fulfill({json: {rows: [row]}});
        await links.getByText("Alice").waitFor();
        const term = "東京 & e\u0301";
        const original = await search(term);
        await page.clock.fastForward(5001);
        for (const [index, response] of [
            {body: "{"},
            {json: {rows: [{...row, title: "x".repeat(512)}]}},
            {status: 503, json: {rows: []}},
            {json: {rows: []}},
        ].entries()) {
            await retry.waitFor();
            assert.equal(await status.innerText(), `Could not load books for ${term}. Try again. Books matching first`);
            assert.deepEqual(await links.allTextContents(), ["Alice"]);
            await field.fill("draft");
            const attempt = await search(term, () => index === 0 ? retry.press("Space") : retry.click());
            assert(await retry.isHidden());
            assert(await field.evaluate(node => node.matches(":focus")));
            assert.equal(await field.inputValue(), "draft");
            if (index === 0) await original.fulfill({json: {rows: []}});
            assert.equal(await status.innerText(), `Searching for ${term}. Books matching first`);
            await attempt.fulfill(response);
        }
        await status.filter({hasText: `No books match ${term}.`}).waitFor();
        assert(await retry.isHidden());
        assert.equal(await links.count(), 0);
        assert.equal(await field.inputValue(), "draft");
        assert.deepEqual(requests, ["first", term, term, term, term, term]);
    } finally {
        await browser?.close();
        rmSync(root, {recursive: true, force: true});
    }
}

check(process.argv[2]).catch(error => {
    console.error(error);
    process.exitCode = 1;
});
