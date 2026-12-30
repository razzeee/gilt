const assert = require("node:assert/strict");
const {serve, liveStatus} = require("./host.cjs");
const {createInterface} = require("node:readline");
const {chromium} = require("playwright-core");

async function visit(browser) {
    const {base, close} = await serve("../build/catalog/server");
    try {
        const page = await browser.newPage({javaScriptEnabled: false});
        await page.goto(base + "?q=Paris");
        const links = page.getByRole("link");
        assert.deepEqual(await links.allTextContents(), ["Café de Flore, Paris"]);
        const field = page.getByRole("textbox", {name: "Query"});
        await field.fill("東京");
        await field.press("Enter");
        await page.waitForURL(base + "?q=%E6%9D%B1%E4%BA%AC");
        assert.deepEqual(await links.allTextContents(), ["東京 <Tokyo> & its gardens"]);
        await page.goBack();
        assert.deepEqual(await links.allTextContents(), ["Café de Flore, Paris"]);
        await page.close();
    } finally {
        await close();
    }
}

async function run(browser) {
    const context = await browser.newContext({
        viewport: {width: 320, height: 940}, reducedMotion: "reduce",
    });
    const errors = [];
    const key = "gilt:catalog:compact_view";
    let page, cdp;
    const role = (role, name) => page.getByRole(role, {name, exact: true});
    const field = () => role("textbox", "Query");
    const toggle = () => role("switch", "Compact view");
    for await (const line of createInterface({input: process.stdin})) {
        const {action, project, name, checked, query, switches, completed, published, status, links} = JSON.parse(line);
        switch (action) {
        case "open":
            page = await context.newPage();
            page.setDefaultTimeout(8000);
            page.on("pageerror", error => errors.push(error.message));
            cdp = await context.newCDPSession(page);
            await cdp.send("Page.setFontSizes", {fontSizes: {standard: 24}});
            await page.goto(`http://127.0.0.1:${process.argv[2]}/${project}/web/`);
            break;
        case "close":
            await page.close();
            assert.deepEqual(errors, []);
            break;
        case "advance":
            await page.evaluate(() => {
                const now = performance.now.bind(performance);
                performance.now = () => now() + 5000;
            });
            break;
        case "shot":
            assert(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
            assert(await page.evaluate(() => parseFloat(getComputedStyle(document.documentElement).fontSize) >= 24));
            await page.screenshot({path: `${name}.png`});
            break;
        case "space":
            await page.keyboard.press("Tab");
            assert(await role(name === "Publish" ? "button" : "switch", name)
                .evaluate(node => node.matches(":focus-visible")));
            await page.keyboard.press("Space");
            break;
        case "check": {
            for (const [i, name] of switches.entries())
                assert.equal(await role("switch", name).isChecked(), i < completed);
            const bar = role("progressbar", "Complete");
            assert.deepEqual(await bar.evaluate(p => [p.value, p.max, p.getAnimations().length]),
                [completed, 4, 0]);
            assert.equal(await role("button", "Publish").isEnabled(), completed === 4);
            assert.equal(await page.getByText("Published", {exact: true}).isVisible(), published);
            await liveStatus(cdp, published ? "Published" : `${completed} of 4`);
            break;
        }
        case "click":
            await role(["Build signed", "Compact view"].includes(name) ? "switch" : "button", name).click();
            break;
        case "compact":
            assert.equal(await toggle().isChecked(), checked);
            if (checked) assert.deepEqual(await page.evaluate(() => ({...localStorage})), {[key]: "1"});
            break;
        case "corrupt":
            await page.evaluate(key => localStorage.setItem(key, "1\n"), key);
            break;
        case "deny":
            await page.evaluate(() => {
                Storage.prototype.setItem = () => { throw new DOMException("Full", "QuotaExceededError"); };
            });
            break;
        case "writeError":
            assert.equal(await page.getByRole("alert").innerText(), "Could not save Compact view.");
            break;
        case "submit":
        case "edit":
            await field().fill(query);
            if (action === "submit") await field().press("Enter");
            assert(await field().evaluate(node => node.matches(":focus")));
            break;
        case "draft":
            assert.equal(await field().inputValue(), query);
            break;
        case "status":
        case "unchanged": {
            const output = role("status", "Results");
            if (action === "status") await page.getByText(status, {exact: true}).waitFor();
            assert.equal(await output.innerText(), status);
            assert.deepEqual(await page.getByRole("link").allTextContents(), links);
            await liveStatus(cdp, status);
            break;
        }
        default:
            throw Error(action);
        }
        console.log("ok");
    }
}

(async () => {
    const browser = await chromium.launch({executablePath: process.env.CHROMIUM});
    try {
        await visit(browser);
        await run(browser);
    } finally {
        await browser.close();
    }
})();
