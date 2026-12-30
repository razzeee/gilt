const assert = require("node:assert/strict");
const {execFileSync, spawn} = require("node:child_process");
const {once} = require("node:events");
const {mkdtempSync, rmSync} = require("node:fs");
const {tmpdir} = require("node:os");
const {join} = require("node:path");
const {chromium} = require("playwright-core");

async function check(page, url) {
    const errors = [];
    page.on("pageerror", error => errors.push(error.message));
    page.on("requestfailed", request => errors.push(request.url()));
    page.on("response", response => {
        if (response.status() >= 400) errors.push(response.url());
    });
    await page.route("**/*", route => new URL(route.request().url()).origin === url
        ? route.continue() : route.abort());
    await page.goto(url);
    const button = page.getByRole("button", {name: "Increment", exact: true});
    const count = page.getByRole("status", {name: "Count", exact: true});
    assert.equal(await button.evaluate(element => element.localName), "button");
    await page.keyboard.press("Tab");
    for (const [value, action] of [["0", null], ["1", "Enter"], ["2", "Space"], ["3", "click"]]) {
        if (action === "click") await button.click();
        else if (action) await page.keyboard.press(action);
        if (action !== "click") {
            assert(await button.evaluate(element => element.matches(":focus-visible")
                && getComputedStyle(element).outlineStyle !== "none"));
        }
        assert.equal(await count.innerText(), value);
        assert.match(await count.ariaSnapshot(), new RegExp(`\\b${value}\\b`));
        assert(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
    }
    assert.deepEqual(errors, []);
}

async function catalog(page, url) {
    await page.goto(url);
    const field = page.getByRole("textbox", {name: "Query"});
    const status = page.getByRole("status", {name: "Results"});
    const list = page.getByRole("list", {name: "Results"});
    await field.focus();
    const cdp = await page.context().newCDPSession(page);
    await cdp.send("Input.imeSetComposition", {text: "東", selectionStart: 1, selectionEnd: 1});
    await cdp.send("Input.insertText", {text: "東京"});
    await field.selectText();
    await field.press("Enter");
    assert.equal(await status.innerText(), "Books matching 東京");
    assert.deepEqual(await field.evaluate(e => [e === document.activeElement, e.selectionStart, e.selectionEnd]),
        [true, 0, 2]);
    const link = list.getByRole("link", {name: "東京 <Tokyo> & its gardens"});
    const original = await link.elementHandle();
    await field.press("Control+c");
    await field.press("Backspace");
    await field.press("Enter");
    assert.equal(await status.innerText(), "All books");
    assert(await link.evaluate((e, old) => e === old, original));
    await list.getByRole("link").last().scrollIntoViewIfNeeded();
    assert(await list.evaluate(e => e.scrollTop > 0 && e.scrollWidth <= e.clientWidth));
    await field.press("Control+v");
    await page.getByRole("button", {name: "Search"}).click();
    assert.equal(await field.inputValue(), "東京");
    assert.equal(await list.getByRole("link").count(), 1);
    assert.equal(await link.getAttribute("href"), "https://en.wikipedia.org/wiki/Gardens_of_Tokyo");
    await field.fill("e\u0301 <img> $&");
    await field.press("Enter");
    assert.equal(await status.innerText(), "No books match e\u0301 <img> $&.");
    assert.equal(await list.getByRole("link").count(), 0);
    assert(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
}

async function navigation(page, url) {
    await page.goto(url);
    const field = page.getByRole("textbox", {name: "Query"});
    const status = page.getByRole("status", {name: "Results"});
    const links = page.getByRole("list", {name: "Results"}).getByRole("link");
    const query = "東京 <Tokyo> &";
    await field.fill(query);
    await field.press("Enter");
    const bookmark = page.url();
    assert.equal(bookmark, url + "?q=%E6%9D%B1%E4%BA%AC+%3CTokyo%3E+%26");
    async function checkBookmark() {
        assert.equal(page.url(), bookmark);
        assert.equal(await field.inputValue(), query);
        assert.equal(await status.innerText(), `Books matching ${query}`);
        assert.deepEqual(await links.allTextContents(), ["東京 <Tokyo> & its gardens"]);
    }
    await field.fill("");
    await page.getByRole("button", {name: "Search"}).click();
    assert.equal(page.url(), url + "?q=");
    await field.press("Enter");
    await page.goBack();
    await checkBookmark();
    await page.goBack();
    assert.equal(page.url(), url);
    assert.equal(await field.inputValue(), "");
    assert.equal(await status.innerText(), "Enter a title or leave it blank to see all books.");
    assert.equal(await links.count(), 0);
    await page.goForward();
    await checkBookmark();
    await page.goForward();
    assert.equal(page.url(), url + "?q=");
    assert.equal(await field.inputValue(), "");
    assert.equal(await status.innerText(), "All books");
    await page.goto(url);
    await page.goto(bookmark);
    await checkBookmark();
    await page.reload();
    await checkBookmark();
    const destination = "https://en.wikipedia.org/wiki/Gardens_of_Tokyo";
    await page.context().route(destination, route => route.fulfill({body: "Tokyo"}));
    const [tab] = await Promise.all([
        page.context().waitForEvent("page", {timeout: 5000}),
        links.click({modifiers: ["Control"]}),
    ]);
    assert.equal(tab.url(), destination);
    await tab.close();
    await checkBookmark();
}

async function run(compiler) {
    assert(compiler, "Pass the installed gilt compiler path");
    const root = mkdtempSync(join(tmpdir(), "gilt-web-"));
    const out = join(root, "site");
    let server, browser;
    try {
        execFileSync(compiler, ["build", join(__dirname, "../examples/counter"),
            "--target", "web", "--out", out], {stdio: "inherit"});
        server = spawn("python3", ["-u", "-m", "http.server", "0", "--bind", "127.0.0.1",
            "--directory", out], {stdio: ["ignore", "pipe", "inherit"]});
        const [line] = await Promise.race([once(server.stdout, "data"),
            once(server, "exit").then(() => { throw Error("HTTP server stopped"); })]);
        const port = String(line).match(/port (\d+)/)[1];
        browser = await chromium.launch({executablePath: process.env.CHROMIUM});
        const page = await browser.newPage({viewport: {width: 320, height: 180}});
        page.setDefaultTimeout(5000);
        await check(page, `http://127.0.0.1:${port}`);
        execFileSync(compiler, ["build", join(__dirname, "../examples/catalog"),
            "--target", "web", "--out", join(out, "catalog")], {stdio: "inherit"});
        await catalog(page, `http://127.0.0.1:${port}/catalog/`);
        await navigation(page, `http://127.0.0.1:${port}/catalog/`);
    } finally {
        server?.kill();
        await browser?.close();
        rmSync(root, {recursive: true, force: true});
    }
}

run(process.argv[2]).catch(error => {
    console.error(error);
    process.exitCode = 1;
});
