# Run the station finder offline

Put `gilt`, `gilt-web` and Z3 on `PATH`. From the repository root, build
into a new directory and serve it on the loopback interface:

```sh
python3 examples/browser-search/offline/build.py target/stations
python3 -m http.server 8000 --bind 127.0.0.1 --directory target/stations
```

Open <http://127.0.0.1:8000/>. Search for `Tokyo`, then `Kyoto`. The first
Kyoto request per mount returns an invalid decimal ID. Tokyo stays visible
until Retry succeeds. Search for `York` to clear the list. Cancel a search
during the 1.5 second delay and let its response arrive. Retry repeats the
canceled query even if you edited the field.

## Replace the data source

Pass `mount(document, request)` in `index.html`. The adapter receives the
trimmed query and `{success, failure}`. Call `success` with the original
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

Report transport errors through `failure(error)` with an `Error`. The
adapter owns timeouts and resource cleanup. It must leave the DOM alone.
Cancel invalidates the response and lets the transport finish. Call the
function returned by `mount` to remove listeners and discard pending replies.

## Check the evidence

`manifest.json` lists SHA-256 hashes for the published files. The web
compiler's `app/build.json` records the proof that `canSearch` accepts
positive lengths and lists the runtime decoder and string operation.
`transitions.proof.json` records the scalar proofs for starting, canceling
and finishing a request. The build checks both committed contract snapshots.

To exercise the emitted modules, use Node with `playwright-core` 1.45 or
later and its Chromium binary already installed. No server is needed:

```sh
node examples/browser-search/offline/check.cjs target/stations target/screenshots > target/browser.json
```

The check runs Chromium offline, serves local files through request
interception and advances a virtual clock. At 960 pixels it clicks the
buttons. At 320 pixels it uses only the keyboard. In both runs, tabbing
to Cancel and letting the response arrive should return focus to Station
name. If Search has focus, it should keep it.

The replay also completes two searches in reverse order, repeats replies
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
