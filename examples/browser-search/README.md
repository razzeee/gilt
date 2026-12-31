# Check two-source search

Run from the repository root on Linux with Z3, Python 3, GCC and Node.js.
Build a standalone stage once with `scripts/dev build stage` or set
`GILT_DRIVER` to the absolute path of an existing stage's `gilt-driver`.
Use a fresh output directory.

```sh
out=$(mktemp -d)
src=examples/browser-search
python3 "$src/offline/build.py" "$out/site"
cp "$out/site/policy.mjs" "$out/site/pair.mjs" "$src/pair-controller.mjs" \
   "$src/check-pair.mjs" "$src/check-native.mjs" "$out/"
node "$out/check-pair.mjs"
```

The build checks the query, transitions and pair policies against their
contract snapshots. The proofs cover pure decisions such as rejecting a
duplicate source. The Node check runs the emitted policies on boundary
cases including the last request identity.

## Run the native client

The separate native reference check uses the Cargo build of `gilt`,
GNU ld and the libcurl development files.

```sh
gilt runtime "$src/native.gilt" --backend c --out "$out/native"
cat "$out/native/program.c" tests/fixtures/search_cleanup.c > "$out/search.c"
for workers in 1 2; do
  gcc -pthread -DGILT_TASK_WORKERS="$workers" -DGILT_TASK_LIMIT=2 \
    -DGILT_TASK_QUEUE=2 -DGILT_TASK_BYTES=2 -DGILT_IO_HANDLES=2 \
    -DGILT_IO_TRANSFERS=2 -DGILT_IO_ALLOCATIONS=2 -DGILT_IO_PENDING_BYTES=1026 \
    "$out/search.c" -Wl,--wrap=curl_easy_cleanup,--wrap=free,--wrap=pthread_create \
    -lcurl -o "$out/search" || exit 1
  node "$out/check-native.mjs" "$out/search" "$workers" || exit 1
done
```

The loopback server completes the left GET first with one host worker.
With two, it waits for both requests and replies on the right first.
The fixture line-buffers stdout so the driver sees that reply before
releasing the left request. It checks worker counts, libcurl cleanup
and buffer release. Only the successful pair publishes `[7, 3]`.
The driver passes the previous pair as arguments 4 and 5. After the right
reply it writes the current group to stdin, `1` for the original request or
`2` for a replacement. The client checks that byte before publication and
prints a publication flag followed by the visible pair. Timeout, cancellation
and replacement leave the previous pair visible.

## Run the offline browser

With the [offline prerequisites](offline/README.md) installed, run:

```sh
node "$src/offline/check.cjs" "$out/site" > "$out/browser.json"
```

Chromium exercises both reply orders, cancellation, disposal and late
callbacks with a virtual clock. Abort requests cannot establish when
an external host stops using memory.

## Check the schedule bounds

```sh
cargo test --locked --test web_records \
  pair_ -- --include-ignored
```

This test also compares the controller and a compiled channel example
with a model over 96 schedules. The bounds are 16 queued schedules,
five steps and 32 trace events. Lowering a bound can leave exploration
incomplete. The test replays a faulty controller that publishes the first
success. Neither this model nor the host runs prove all schedules safe.
