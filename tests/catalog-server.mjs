import assert from "node:assert/strict";
import {spawn} from "node:child_process";
import {once} from "node:events";
import {join} from "node:path";
import {createInterface} from "node:readline";

const server = spawn(process.execPath, [join(process.argv[2], "server.mjs"), "0"],
    {stdio: ["ignore", "pipe", "inherit"]});
const closed = once(server, "close");
try {
    const lines = createInterface({input: server.stdout});
    const {value: base} = await lines[Symbol.asyncIterator]().next();
    assert.match(base, /^http:\/\/127\.0\.0\.1:\d+\/$/);
    async function get(path, status = 200, type = "text/html") {
        const response = await fetch(base + path);
        assert.equal(response.status, status);
        assert.equal(response.headers.get("content-type").split(";")[0], type);
        return response.text();
    }
    const page = await get("?q=%E6%9D%B1%E4%BA%AC");
    assert.match(page, /<form method="get" action="\/">/);
    assert.match(page, /<label>Query<input name="q" value="東京"/);
    assert.match(page, /<button type="submit">Search<\/button>/);
    assert.match(page, /<output aria-label="Results">Books matching 東京<\/output>/);
    assert.ok(page.includes('<li><a href="https://en.wikipedia.org/wiki/Gardens_of_Tokyo">東京 &lt;Tokyo&gt; &amp; its gardens</a></li>'));
    assert.doesNotMatch(page, /Café/);
    assert.match(page, /rel="stylesheet" href="\.\/style.css"/);
    assert.match(page, /<script type="module" src="\.\/start.mjs"><\/script>/);
    assert.match(await get("style.css", 200, "text/css"), /form input/);
    for (const asset of ["start.mjs", "application.mjs"])
        assert.ok((await get(asset, 200, "text/javascript")).length > 0);
    assert.match(await get(""), /Enter a title or leave it blank/);
    assert.match(await get("index.html?q="), /All books/);
    const [special, paris] = await Promise.all([
        get("?q=%22%27%3Cb%3E+%26%2B%24%26"), get("?q=Caf%C3%A9+de+Flore"),
    ]);
    assert.ok(special.includes('value="&quot;&#39;&lt;b&gt; &amp;+$&amp;"'));
    assert.ok(special.includes("No books match &quot;&#39;&lt;b&gt; &amp;+$&amp;."));
    assert.doesNotMatch(special, /Café|<b>/);
    assert.match(paris, /Café de Flore, Paris/);
    assert.doesNotMatch(paris, /&quot;|Tokyo/);
    for (const invalid of ["%FF", "%", "%0A", "%00", "Paris&q=Tokyo"])
        assert.match(await get("?q=" + invalid, 400), /Invalid search/);
    for (const path of ["missing", "server.mjs", "build.json"])
        assert.match(await get(path, 404), /<a href="\/">Search the catalog<\/a>/);
    const post = await fetch(base, {method: "POST"});
    assert.equal(post.status, 405);
    assert.equal(post.headers.get("allow"), "GET");
} finally {
    server.kill();
    await closed;
}
