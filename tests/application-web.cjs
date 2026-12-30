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

async function checklist(page, url) {
    await page.goto(url);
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
        assert(await control.evaluate(e => e.matches(":focus-visible")));
        await expect((2 << i) - 1, i + 1);
    }
    await page.keyboard.press("Tab");
    await page.keyboard.press("Enter");
    await expect(15, 4, true);
    let mask = 15;
    for (const next of [14, 10, 11, 9, 8, 12, 13, 5, 4, 6, 2, 3, 1, 0, 1, 3, 7, 15]) {
        await switches[Math.log2(mask ^ next)].click();
        await expect(next, next.toString(2).replaceAll("0", "").length);
        mask = next;
    }
    await publish.click();
    await expect(15, 4, true);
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
        await checklist(page, `http://127.0.0.1:${port}/checklist/`);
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
