const assert = require("node:assert/strict");
const {execFileSync, spawn} = require("node:child_process");
const {once} = require("node:events");
const {mkdtempSync, rmSync} = require("node:fs");
const {tmpdir} = require("node:os");
const {join} = require("node:path");
const {chromium} = require("playwright-core");

async function liveStatus(cdp, text) {
    const {nodes} = await cdp.send("Accessibility.getFullAXTree");
    const byId = new Map(nodes.map(node => [node.nodeId, node]));
    assert(nodes.some(node => !node.ignored && node.role.value === "status"
        && node.properties.some(p => p.name === "live" && p.value.value === "polite")
        && node.childIds.some(id => byId.get(id)?.name?.value === text)),
        `Missing live status: ${text}`);
}

async function focusVisible(control) {
    assert(await control.evaluate(e => {
        const style = getComputedStyle(e);
        const ring = parseFloat(style.outlineWidth) + parseFloat(style.outlineOffset);
        const box = e.getBoundingClientRect();
        const list = e.closest("ul")?.getBoundingClientRect();
        return e.matches(":focus-visible") && style.outlineStyle !== "none"
            && box.left >= ring && box.right + ring <= innerWidth
            && box.top >= ring && box.bottom + ring <= innerHeight
            && (!list || (box.top >= list.top + ring && box.bottom + ring <= list.bottom
                && box.left >= list.left + ring && box.right + ring <= list.right));
    }), `Clipped or missing keyboard focus on ${control}`);
}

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

async function checklist(page, url) {
    await page.goto(url);
    const cdp = await page.context().newCDPSession(page);
    const switches = ["Tests passed", "Docs updated", "Changes reviewed", "Build signed"]
        .map(name => page.getByRole("switch", {name, exact: true}));
    const publish = page.getByRole("button", {name: "Publish", exact: true});
    const progress = page.getByRole("progressbar", {name: "Complete", exact: true});
    const published = page.getByText("Published", {exact: true});
    async function expect(mask, count, done = false) {
        for (const [i, control] of switches.entries()) {
            assert.equal(await control.isChecked(), Boolean(mask & (1 << i)));
        }
        assert.equal(await progress.evaluate(p => p.value), count);
        assert.equal(await progress.evaluate(p => p.max), 4);
        assert.equal(await publish.isEnabled(), count === 4);
        assert.equal(await published.isVisible(), done);
        assert(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
    }
    await expect(0, 0);
    for (const [i, control] of switches.entries()) {
        await page.keyboard.press("Tab");
        await page.keyboard.press("Space");
        await focusVisible(control);
        await expect((2 << i) - 1, i + 1);
        await liveStatus(cdp, `${i + 1} of 4`);
        assert(await progress.evaluate(p => p.getAnimations().length === 0));
    }
    await page.keyboard.press("Tab");
    await page.keyboard.press("Enter");
    await expect(15, 4, true);
    await focusVisible(publish);
    await liveStatus(cdp, "Published");
    let mask = 15;
    for (const next of [14, 10, 11, 9, 8, 12, 13, 5, 4, 6, 2, 3, 1, 0, 1, 3, 7, 15]) {
        await switches[Math.log2(mask ^ next)].click();
        await expect(next, next.toString(2).replaceAll("0", "").length);
        mask = next;
    }
    await publish.click();
    await expect(15, 4, true);
}

async function preferences(page, url) {
    await page.goto(url);
    const toggle = page.getByRole("switch", {name: "Compact view"});
    const field = page.getByRole("textbox", {name: "Query"});
    const row = page.getByRole("listitem").first();
    const storage = () => page.evaluate(() => ({...localStorage}));
    assert.equal(await toggle.isChecked(), false);
    await field.fill("gardens");
    await field.press("Enter");
    const height = (await row.boundingBox()).height;
    assert.deepEqual(await storage(), {});
    await toggle.press("Space");
    assert((await row.boundingBox()).height < height);
    const key = "gilt:catalog:compact_view";
    assert.deepEqual(await storage(), {[key]: "1"});
    await page.goBack();
    assert(await toggle.isChecked());
    await page.goForward();
    await page.reload();
    assert(await toggle.isChecked());
    await field.fill("gardens");
    await field.press("Enter");
    assert((await row.boundingBox()).height < height);
    await toggle.click();
    assert.equal((await row.boundingBox()).height, height);
    assert.deepEqual(await storage(), {[key]: "0"});
    await page.evaluate(key => localStorage.setItem(key, "1\n"), key);
    await page.reload();
    assert.equal(await toggle.isChecked(), false);
    await page.evaluate(() => {
        const write = Storage.prototype.setItem;
        Storage.prototype.setItem = () => {
            Storage.prototype.setItem = write;
            throw new DOMException("Full", "QuotaExceededError");
        };
    });
    await toggle.click();
    assert.equal(await page.getByRole("alert").innerText(), "Could not save Compact view.");
    await field.fill("東京");
    await field.press("Enter");
    assert.equal(await page.getByRole("status", {name: "Results"}).innerText(), "Books matching 東京");
    assert.deepEqual(await storage(), {[key]: "1\n"});
    await toggle.click();
    assert.equal(await page.getByRole("alert").count(), 0);
    assert.deepEqual(await storage(), {[key]: "0"});
}

async function catalog(page, url) {
    await page.goto(url);
    const field = page.getByRole("textbox", {name: "Query"});
    const status = page.getByRole("status", {name: "Results"});
    const list = page.getByRole("list", {name: "Results"});
    await page.keyboard.press("Tab");
    await focusVisible(field);
    const cdp = await page.context().newCDPSession(page);
    await cdp.send("Input.imeSetComposition", {text: "東", selectionStart: 1, selectionEnd: 1});
    await cdp.send("Input.insertText", {text: "東京"});
    await field.selectText();
    await field.press("Enter");
    assert.equal(await status.innerText(), "Books matching 東京");
    await liveStatus(cdp, "Books matching 東京");
    assert.deepEqual(await field.evaluate(e => [e === document.activeElement, e.selectionStart, e.selectionEnd]),
        [true, 0, 2]);
    const link = list.getByRole("link", {name: "東京 <Tokyo> & its gardens"});
    const original = await link.elementHandle();
    await field.press("Control+c");
    await field.press("Backspace");
    await field.press("Enter");
    assert.equal(await status.innerText(), "All books");
    await liveStatus(cdp, "All books");
    assert(await link.evaluate((e, old) => e === old, original));
    await page.keyboard.press("Tab");
    await focusVisible(page.getByRole("button", {name: "Search"}));
    await page.keyboard.press("Tab");
    await focusVisible(page.getByRole("switch", {name: "Compact view"}));
    for (const result of await list.getByRole("link").all()) {
        await page.keyboard.press("Tab");
        await focusVisible(result);
    }
    assert(await list.evaluate(e => e.scrollTop > 0 && e.scrollWidth <= e.clientWidth));
    await field.press("Control+v");
    await page.getByRole("button", {name: "Search"}).click();
    assert.equal(await field.inputValue(), "東京");
    assert.equal(await list.getByRole("link").count(), 1);
    assert.equal(await link.getAttribute("href"), "https://en.wikipedia.org/wiki/Gardens_of_Tokyo");
    await field.fill("e\u0301 <img> $&");
    await field.press("Enter");
    assert.equal(await status.innerText(), "No books match e\u0301 <img> $&.");
    await liveStatus(cdp, "No books match e\u0301 <img> $&.");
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
        execFileSync(compiler, ["build", join(__dirname, "../examples/checklist"),
            "--target", "web", "--out", join(out, "checklist")], {stdio: "inherit"});
        server = spawn("python3", ["-u", "-m", "http.server", "0", "--bind", "127.0.0.1",
            "--directory", out], {stdio: ["ignore", "pipe", "inherit"]});
        const [line] = await Promise.race([once(server.stdout, "data"),
            once(server, "exit").then(() => { throw Error("HTTP server stopped"); })]);
        const port = String(line).match(/port (\d+)/)[1];
        browser = await chromium.launch({executablePath: process.env.CHROMIUM});
        const page = await browser.newPage({viewport: {width: 320, height: 180}});
        page.setDefaultTimeout(5000);
        await check(page, `http://127.0.0.1:${port}`);
        const report = JSON.parse(execFileSync(compiler, ["build", join(__dirname, "../examples/catalog"),
            "--target", "web", "--out", join(out, "catalog"), "--json"]));
        assert.deepEqual(report.targets[0].required_services, ["dom", "localStorage"]);
        assert.equal(report.targets[0].limits.preference_bytes, 1);
        await checklist(page, `http://127.0.0.1:${port}/checklist/`);
        await catalog(page, `http://127.0.0.1:${port}/catalog/`);
        await page.emulateMedia({reducedMotion: "reduce"});
        const cdp = await page.context().newCDPSession(page);
        await cdp.send("Page.setFontSizes", {fontSizes: {standard: 24}});
        await page.setViewportSize({width: 320, height: 320});
        await checklist(page, `http://127.0.0.1:${port}/checklist/`);
        await catalog(page, `http://127.0.0.1:${port}/catalog/`);
        await preferences(page, `http://127.0.0.1:${port}/catalog/`);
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
