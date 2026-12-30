import assert from "node:assert/strict";
import {execFileSync} from "node:child_process";
import {once} from "node:events";
import {readFileSync, writeFileSync} from "node:fs";
import {createServer} from "node:http";
import {join} from "node:path";
import {addDetails, serve} from "./applications/host.cjs";

const [, , tool, project, out] = process.argv;
const requests = [];
const malformed = JSON.parse(readFileSync(new URL("./applications/malformed.json", import.meta.url)));
const row = {id: "18446744073709551615", title: "First", href: "https://example.org/"};
const first = '東京 & e\u0301"</script>';
const second = "Paris";
const held = new Map([first, second].map(query => [query, Promise.withResolvers()]));
const upstream = createServer((request, response) => {
    const url = new URL(request.url, "http://localhost");
    const query = url.searchParams.get("query");
    requests.push([url.pathname, query]);
    if (held.has(query)) return held.get(query).resolve(response);
    if (Object.hasOwn(malformed, query)) return response.end(malformed[query]);
    switch (query) {
    case "slow": return response.write('{"rows":');
    case "offline": return response.writeHead(503).end("private upstream error");
    case "redirect": return response.writeHead(302, {Location: "/other?query=blocked"}).end();
    case "invalid": return response.end(JSON.stringify({rows: [{...row, id: 1}]}));
    case "blank": return response.end(JSON.stringify({rows: [{...row, title: "\u00a0"}]}));
    case "extra": return response.end(JSON.stringify({rows: [], ignored: "\0"}));
    case "large": return response.end(JSON.stringify({rows: [{...row, title: "x".repeat(512)}]}));
    case "many": return response.end(JSON.stringify({rows: [row, {...row, id: "2"}]}));
    default: return response.end('{"rows":[]}');
    }
});
upstream.listen(0, "127.0.0.1");
await once(upstream, "listening");
const path = join(project, "results.json");
const service = {url: `http://127.0.0.1:${upstream.address().port}/search`,
    maxBytes: 512, maxRows: 1, timeoutMs: 1500};
writeFileSync(path, JSON.stringify({...JSON.parse(readFileSync(path)), service}));
addDetails(project);
execFileSync(tool, ["build", project, "--target", "server", "--out", out]);
const {base, close} = await serve(out);
try {
    async function search(query, status = 200) {
        const response = await fetch(base + "?q=" + encodeURIComponent(query));
        const page = await response.text();
        assert.equal(response.status, status, page);
        return page;
    }
    function state(page) {
        return JSON.parse(page.match(/<script type="application\/json" id="catalog-state">(.*?)<\/script>/s)[1]);
    }
    async function failure(query, status) {
        const page = await search(query, status);
        assert.ok(page.includes(`value="${query}"`));
        assert.ok(page.includes(`Could not load books for ${query}. Try again.`));
        assert.doesNotMatch(page, /private upstream error|<li>/);
        assert.deepEqual(state(page), {query, failed: true});
    }
    const idle = await search("");
    assert.deepEqual(requests, []);
    assert.match(idle, /class="column"[^>]*>.*class="row"[^>]*>.*Edition<output[^>]*>12<\/output>.*<\/div>.*Available/s);
    const a = search(first);
    const one = await held.get(first).promise;
    const b = search(second);
    const two = await held.get(second).promise;
    const book = {...row, title: 'Second </script><b> &', href: "https://example.org/?a=1&b=2"};
    two.end(JSON.stringify({rows: [book]}));
    const paris = await b;
    await failure("offline", 502);
    one.end(JSON.stringify({rows: [row]}));
    const tokyo = await a;
    assert.match(tokyo, /value="東京 &amp; e\u0301&quot;&lt;\/script&gt;"/);
    assert.match(tokyo, />First<\/a>/);
    assert.doesNotMatch(tokyo, /Paris|Second/);
    assert.match(paris, /value="Paris"/);
    assert.ok(paris.includes('href="https://example.org/?a=1&amp;b=2">Second &lt;/script&gt;&lt;b&gt; &amp;</a>'));
    assert.doesNotMatch(paris, /東京|First|<b>/);
    assert.deepEqual(state(tokyo), {query: first, rows: [row], failed: false});
    assert.deepEqual(state(paris), {query: second, rows: [book], failed: false});
    const errors = ["invalid", "large", "many", "redirect", "blank", "extra", ...Object.keys(malformed)];
    for (const query of errors) await failure(query, 502);
    await failure("slow", 504);
    assert.deepEqual(requests, [first, second, "offline", ...errors, "slow"].map(query => ["/search", query]));
    assert.match(await search("missing"), /No books match missing\./);
} finally {
    upstream.close();
    await close();
}
