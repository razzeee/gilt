# Run the station finder offline

Use Python 3, Node.js and Z3. From the repository root, build the compiler
once with `scripts/dev build stage`. To use another stage, set `GILT_DRIVER`
to the absolute path of its `gilt-driver`. The builder runs `scripts/gilt-web`
against the reviewed snapshots. Build into a new directory and serve it on
the loopback interface:

```sh
python3 examples/browser-search/offline/build.py target/stations
python3 -m http.server 8000 --bind 127.0.0.1 --directory target/stations
```

Open <http://127.0.0.1:8000/>. Search for `Tokyo`, then `Kyoto`. The first
Kyoto request per mount returns an invalid decimal ID. Tokyo stays visible
until Retry succeeds. Search for `York` to clear the list. Cancel a search
during the 1.5 second delay. Retry repeats the canceled query even if you
edited the field.

## Replace the data source

The default search asks two local sources for stations. Pass
`mount(document, [first, second])` in `index.html` to replace both, or
`mount(document, request)` to use a single source. Each adapter receives the
trimmed query and `{success, failure, signal}`. Call `success` with the original
JSON text so the decoder can check duplicate keys and exact IDs. For example:

```js
function request(query, {success, failure}) {
  if (query === 'Rome') {
    success('{"results":[{"title":"Roma Termini","id":"9007199254740993"}]}');
  } else {
    success('{"results":[]}');
  }
}
```

Report transport errors through `failure(error)` with an `Error`. The pair
queues at most one reply per source and decodes one source per timer turn.
Both must succeed. The combined list keeps source order and accepts at most
three stations. The adapter checks this total before accepting the second
page. A failed search leaves the previous results visible.

Cancel, replacement and disposal invalidate the group and signal pending
sources to abort. A failed source also signals its pending sibling. An abort
request does not confirm that the host stopped. Each adapter owns its
timeouts and cleanup until the host releases its resources. Call `failure`
after abort cleanup if no reply arrived. The first callback releases the
slot, even after disposal. The page allows six outstanding paired operations
across mounts. If fewer than two slots remain, a search fails before either
source starts. Adapters must
leave the DOM alone. Late callbacks cannot publish. Call the function
returned by `mount` to remove listeners.

## Check the evidence

`manifest.json` lists SHA-256 hashes for the published files. The web
compiler's `app/build.json` records the proof that `canSearch` accepts
positive lengths and lists the runtime decoder and string operation.
`transitions.proof.json` records the scalar proofs for starting, canceling
and finishing a request. `pair.proof.json` records the proof for accepting
a source reply and publishing the pair. The build checks all three contract
snapshots.

To exercise the emitted modules, use Node with `playwright-core` 1.45 or
later and its Chromium binary already installed. No server is needed:

```sh
node examples/browser-search/offline/check-paired.mjs target/stations
node examples/browser-search/offline/check.cjs target/stations target/screenshots > target/browser.json
```

The check runs Chromium offline, serves local files through request
interception and advances a virtual clock. At 960 pixels it clicks the
buttons. At 320 pixels it uses only the keyboard. In both runs, tabbing
to Cancel and letting the response arrive should return focus to Station
name. If Search has focus, it should keep it.

The replay completes paired sources in both orders, edits the field between
timer turns and delivers callbacks after abort and disposal. It also
completes two searches in reverse order, repeats replies
and submits or remounts during a focus change. It checks request and
listener counts and verifies that a failed remount keeps the prior view.

The check fails on an incorrect control name, focus, result list, status
message or horizontal overflow. It checks the text and polite live region
in Chromium's accessibility tree. It cannot verify what a screen reader
speaks.

Each PNG filename gives the viewport width and the step number in the
report, starting at 1. For example, `320-5.png` shows the invalid Kyoto
response and `320-7.png` shows the successful retry. Omit the screenshot
directory to run the same checks without saving images.

The solver does not check decoding, event delivery, the DOM or timing.
