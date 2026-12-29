# Check a local reading

Use the Cargo build of gilt on Linux x86-64 with Z3, GCC, libcurl development
files, GNU coreutils and Python 3. The installed self-hosted compiler lacks
the reviewed JSON shared library build. Set `GILT` to the Cargo binary if
`gilt` on your path is the installed compiler.

From the repository root, run the offline fixture with `prlimit` available:

```sh
GILT=target/debug/gilt python3 -I tests/reading.py
```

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
