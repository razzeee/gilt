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
node examples/browser-search/offline/check.cjs target/stations > target/browser.json
```

The check runs Chromium offline, serves local files through request
interception and advances a virtual clock. It exits unsuccessfully on a
status or list mismatch. The browser report covers those examples only.
The solver does not check decoding, event delivery, the DOM or timing.
