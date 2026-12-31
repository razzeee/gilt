# Check a local reading

For the combined native and browser reference check, use the Cargo build
of gilt on Linux x86-64 with Z3, GCC, libcurl development files, GNU
coreutils, Python 3, Node.js and `prlimit`. The [browser check](#browser)
also runs with a standalone stage.

From the repository root, with Cargo dependencies cached, run:

```sh
cargo build --locked --offline --bin gilt
export GILT="$PWD/target/debug/gilt"
"$GILT" --help
python3 -I tests/reading.py
```

Check the help for `--target web`, `--view FILE` and `std.v1.file`.
If you set `CARGO_TARGET_DIR`, use its `debug/gilt` instead. The tests
run the web module in Node and start an IPv4 loopback server for the
native application. They compare the reports byte for byte and check
that neither adapter accepts a malformed reading.

## Browser

With Python 3, Node.js, GNU coreutils and Z3 available, run
`scripts/dev build stage` once. Build the web module and try the adapter
offline:

```sh
web=$(mktemp -d)
GILT="$PWD/scripts/gilt-web" sh examples/reading/build-web.sh "$web/app"
(cd "$web/app" && node --input-type=module -e '
  import {makeReport} from "./browser.mjs";
  const utf8 = new TextEncoder();
  console.log(makeReport(utf8.encode(`{"limit":"42"}`),
                         utf8.encode(`{"label":"east","value":"42"}`)))')
```

In a browser, import `makeReport` from the same module. Pass two
`Uint8Array` values with the original UTF-8 bytes. The browser host
supplies the configuration and response. `makeReport` returns
`{"accepted":true,"label":"east","value":"42"}` for this example.
Invalid input throws `TypeError`. The adapter makes no requests and
writes no files. Keep `browser.sha256` and `build-web.sh` with the
reviewed policy baseline.

`io.gilt` requires native services. `build --target web` and
`runtime --emit module` report `runtime-target` at `file.read`.
The Cargo compiler's `gilt lsp` checks the program without selecting a
target. Remove `import std.v1.file;` to see the missing import at
`file.read`. Restore it to clear the error. Run the build to check target
support.

## Native

To try a single reading, run this in one terminal:

```sh
service=$(mktemp -d)
printf '%s' '{"label":"east","value":"42"}' > "$service/reading"
python3 -m http.server 8080 --bind 127.0.0.1 --directory "$service"
```

In another terminal, build into a new directory and run the application:

```sh
work=$(mktemp -d)
sh examples/reading/build.sh "$work/app"
printf '%s' '{"limit":"42"}' > "$work/config"
python3 "$work/app/run.py" "$work/config" 8080 "$work/report"
cat "$work/report"
```

Expect `{"accepted":true,"label":"east","value":"42"}`. Stop the server
with Ctrl+C. Both integers are unsigned 64-bit values in decimal strings.
A valid reading above the limit produces a report with `accepted:false`.

Keep `build.sh`, `host.sha256` and `policy.contracts.json` from the reviewed
revision. The build checks the host files and schemas and proves that
`accepts` returns true exactly when the value is at most the limit.
`policy/build.json` records that proof. `io/build.json` lists the runtime
services. The proof covers neither the JSON codecs nor host execution.

The Python launcher passes bytes between the native I/O program and the C
adapter. Configuration is limited to 64 bytes. The launcher requests only
`/reading` on IPv4 loopback. The GET allows 4096 header bytes, 512 decoded
body bytes, 250 ms to connect and one second total. Labels must contain
1 to 32 Unicode scalars. Use a trusted local directory with atomic rename
and directory sync. Failures before publication leave the old report intact.
If the commit is uncertain, inspect the report before retrying.
