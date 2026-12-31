---
name: gilt
description: Use when writing or repairing gilt .gilt or .vts files, previewing edits, interpreting counterexamples, or checking protected contracts and compiled outputs with gilt or gilt-web.
---

# Change a verified program

Read the function's callers, `requires`, `ensures` and tests. Identify the
trusted contract file before editing. Keep it independent of the candidate.
Regenerating it from the candidate can hide a regression. If a requirement
conflicts with a protected contract, describe the conflict and request a
separate contract review.

## Standalone compiler

On GNU/Linux x86-64, keep the previous compiler at its original path.
With a trusted verifier and `linux_manifest.py`, run
`python3 scripts/verify_linux.py "$ARCHIVE" --allowed-signers ./allowed_signers
--revision "$EXPECTED_REVISION" --host x86_64-unknown-linux-gnu --prefix
"$prefix" --trial` for a signed archive. Use an existing private prefix
outside projects. Verification needs Python 3.11+, OpenSSH `ssh-keygen`
and the manifest's glibc version or newer. Building needs `/bin/sh`, GCC,
binutils, libc headers, GNU coreutils, sed, `cmp` and Z3 on the host.

Set `trial="$prefix/trial-$(basename "$ARCHIVE" .tar.gz)"`. Run
`"$trial/stage/gilt-driver" samples "$trial/unions.gilt"` for one example.
Use that driver in place of `second/gilt-driver` below. Run
`"$trial/stage/gilt-driver" skills` for the standalone commands and offline
example. `"$trial/gilt" skills` prints this reference guide. Check `build --list-targets`
before building.

To return, run `"$previous" samples "$trial/unions.gilt"` with the saved
compiler path. Leave `PATH`, project files and the active launcher alone.

### Replay an application

With the installed standalone compiler and Node.js 22 or later, run
`gilt init counter --app counter` in an empty directory. Use `counter`
in place of `examples/counter` below. The other starters are `checklist`
and `catalog`. The reference compiler does not build application projects.
Use `gilt lsp` for source errors and `gilt build counter --target web
--out site-out --json` for handler and service diagnostics.

With Node.js, run `second/gilt-driver replay examples/counter increment increment`
in the repository. The driver prints one JSON line per committed state and
view. Expect 0, 1 and 2. Use `second/gilt-driver verify examples/counter`
to check the source contracts separately.

With Node.js and Z3, run `second/gilt-driver build examples/counter --target web --out site-out`
with a new output directory. Serve it with
`python3 -m http.server --bind 127.0.0.1 --directory site-out`.
Open `http://127.0.0.1:8000/`. Tab to Increment and press Enter. Count
should change from 0 to 1.

Set `application` in `gilt.json` to one project-relative `.gilt` source.
`initial()` returns the state. `update(state, message)` returns the next
state. The optional `effect(state, message)` takes the same inputs and
returns `None` or `Some(message)` for immediate delivery after the view
commits. Use `bool`, `u8`, `u16` or `u64` for state and messages. The
standalone compiler supports `Option` payloads of `bool`, `u8` or `u64`.

Declare the view in source order. Each `text_ID(state)` returns a scalar
to display. Each `button_ID(state)` returns the message for that button.
Use unique IDs and pass them to `replay` in activation order.
With Node.js on the path, `gilt lsp` checks application bindings in the
open entry. A button must return the message type that `update` accepts.

In `examples/checklist`, `switch_ID(state)` returns a message and
`checked_ID(state)` returns a `bool`. An optional `enabled_ID(state)`
controls whether a button accepts actions. `progress_ID(state)` and
`maximum_ID(state)` return a `u8` count and a positive `u8` limit.
Keep the count within the limit. `notice_ID(state)` shows the label
when true. Use `emphasis_ID(state)` to highlight a label or button.

Declare `row_ID(state)` or `column_ID(state)` before its children. Return
the gap in logical pixels as a `u8`. Prefix each child ID with `ID__`.
For example, `gilt replay examples/checklist checks__tests_passed` turns
on the first switch. Expect progress of 1 out of 4 and a disabled Publish
button.

Run `second/gilt-driver replay examples/catalog query=東京 query=missing query=`
to check a match, no matches and all books. A form has one
`field_ID(state) -> bool` for required input and one
`submit_ID(state, empty: bool)` that returns a message. Pass `ID=value`
using the field ID. Edits stay in the field until submission.
To decide whether a submission should start work, define
`request_ID(state, message, retry: bool) -> bool` with the submit ID.
Returning false keeps the current view and any pending search. Retry
passes the failed query to the submit handler and sets `retry` to true.

`list_ID(state, key: u64, contains: bool) -> bool` selects rows from
`ID.json` in the project root. Each row has a unique decimal string `id`,
a `title` and an HTTP or HTTPS `href`. `contains` means the title includes
the exact submitted text. `status_ID(state, count: u64) -> u8` selects
a zero-based entry in `statuses`. Use `{query}` for the submitted text.

To use a live list, add `"service":{"url":"http://127.0.0.1:8080/search",
"maxBytes":65536,"maxRows":64,"timeoutMs":5000}` to `results.json`.
The service receives `GET /search?query=...` and returns `{"rows":[...]}`.
Send exactly `id`, `title` and `href` for each row. Omit extra fields.
Use nonblank titles and no NUL characters.
The service selects matches, so `contains` is true for each returned row.
Keep `search.gilt` and its reviewed `search.contracts.json` in the project
root. The standalone compiler pins the original baseline by SHA-256.
Live replay and builds use Z3 and `sha256sum` to prove the ticket decisions.
Replay skips the main proof. Test the transport separately.
Cancel or replace a pending search to stop the request and keep the last results.
Native live builds also need libcurl 7.68 and JSON-GLib 1.10 development files.

Set `"compact": "compact_view"` in the list JSON to reduce row spacing
when `checked_compact_view` is true. Add `"preferences": "catalog"` to
save that switch in the app's configuration directory on Linux or in
the browser's local storage. Choose a unique app ID of up to 63 lowercase
ASCII letters, digits, underscores or hyphens, starting with a letter.
Only one switch can persist. Replay skips storage.

Run `second/gilt-driver build examples/catalog --target server --out catalog-site`
and `node catalog-site/server.mjs 8000`. Open `http://127.0.0.1:8000/?q=Tokyo`
with scripts disabled. The server renders the shared view for each GET.
An absent `q` shows the initial form. An empty `q` shows all books.
With a live service, the server keeps the query in the form on failure.
Expect HTTP 504 for timeouts and 502 for other service failures.
With scripts enabled, the browser keeps early edits and reuses the initial
results without another request. A version mismatch leaves the GET form usable.

On Linux x86-64, install Node.js, Z3, GCC, pkg-config and the GTK 4
development files. Run `second/gilt-driver build examples/counter --target native --out desktop`
in the repository. Run `./desktop/program` with the GTK 4 runtime in a
Wayland or X11 session. Tab to Increment and press Space. The count becomes 1.

Run `second/gilt-driver build examples/counter --target native --target web --out pair`
to publish both after project verification. Run `./pair/native/program` and
serve `pair/web`. Read `pair/build.json` for the source proof and each
target's services and limits. Use a new directory. Add `--json` for the
receipt or diagnostics on stdout.

### Compare compiler results

For transfer checks, run
`python3 -m unittest scripts.test_self_host.SelfHost.test_transfer_policy_on_both_compilers`
after building the debug compiler. It runs the record examples
and compares both compilers' native, JavaScript and Wasm scalar results
with independent expectations. Standalone Wasm needs Clang and `wasm-ld`.

In the compiler checkout, run `bootstrap/gilt bootstrap first` and
`first/gilt-driver rebuild second` with GCC and Z3 on GNU/Linux. Use new output
directories. The seed script only accepts `bootstrap`. Every stage uses
`gilt-driver` and contains no `gilt` script. Run
`second/gilt-driver prove examples/transfer.gilt --baseline
examples/transfer.contracts.json` with Z3. A JSON baseline pins signatures
and contracts. A separate reviewed source also pins tests. Neither check
needs Node. `second/gilt-driver samples examples/transfer.gilt` runs the seven
named examples without Node, Z3 or external compilers.
Use `second/gilt-driver --cli-version 2 prove examples/transfer.gilt`
to prove the functions without comparing a baseline or running examples.
Omit the path to prove project sources. `second/gilt-driver --cli-version 2
verify --trusted-ref HEAD` checks exact contracts and pins their helpers.
For schema 2, the driver checks the reviewed Git source against the
snapshot from `baseline --pin-dependencies` before comparing the candidate.
Keep the definitions, bindings and integer type distinctions intact.
Add `--allow-compatible` to prove that revised integer and Boolean contracts
preserve the reviewed inputs and guarantees. A function named `invariant`
requires induction. Protected builds still require exact contracts.
`second/gilt-driver baseline SOURCE --out NEW.json` proves the source
with Z3 before creating the file. Review the contracts independently
before trusting them. Keep that file fixed while editing the candidate.
Use `second/gilt-driver prove examples/transfer.gilt --baseline
examples/transfer.contracts.json --json` for an inline proof with Z3.
For records and enums, use `second/gilt-driver prove
examples/inventory-adjust.gilt --baseline
examples/inventory-adjust.contracts.json --json`. The snapshot pins
reachable field and case order as well as payload types. Inline proofs
replay scalar, record and enum counterexamples before reporting them.
Check `counterexample_replayed` and read the diagnostic's `expression`
and `counterexample`. A failed inline proof exits 1. An `incomplete`
result exits 2. A timeout or `unknown` leaves the proof incomplete.
Z3 and hashing require `pidfd_open` for timeouts.
JSON reports need `sha256sum` on the system search path and include the input
hashes and per-function results. Add `--modular` to check callers against
callee contracts.
For Unicode labels, use `second/gilt-driver prove tests/fixtures/label-slice.gilt`
and `second/gilt-driver samples tests/fixtures/label-slice.gilt`. The installed
stage checks scalar bounds and UTF-8 byte lengths in inline proofs with a
reviewed source. It supports content comparisons in named examples only.
Slice preconditions can inspect the first scalar of an input. Calls in
preconditions and modular proofs are unsupported for string programs.
Build a copy of the label policy with `second/gilt-driver build candidate.gilt
--baseline tests/fixtures/label-slice.gilt --target native --out app`.
Compile `app/program.c` with `-DGILT_LIBRARY` to link a C caller. Pass a
borrowed `gilt_utf8`, a `uint64_t` start and count in scalars, and an empty
`gilt_utf8 *` output to `gilt_c_v1_label`. Release the owned result with
`gilt_utf8_release`. Only the C backend supports installed label builds.
For a native C executable, run `second/gilt-driver build examples/transfer.gilt
--baseline examples/transfer.contracts.json --out app --json`. The driver
uses `CC` or `gcc` and publishes `app/program`, `app/program.c` and
`app/build.json` together after proof and startup. Use a new directory.
On Linux x86-64, add `--backend direct` to build without a C compiler or
linker. The driver publishes only `program` and `build.json`. Direct startup
checks empty input. Run named examples separately with `gilt-driver samples`.
Repeat `--target` to publish a group with `gilt-driver build`. For example,
`--target native --target web` builds a C executable and a JavaScript module.
Use `--target all` to include Wasm, or `--target all --emit module` for
JavaScript and Wasm alone. Omit `--backend` for groups. The driver publishes
one directory after every target passes its checks. Read each artifact's
hash and startup status in `build.json`. Required translation validation
accepts only a single native direct executable.
If a target fails after proof, `--json` lists the targets attempted so
far and their startup results in `attempts`. The driver publishes no
artifacts for that group.
For JavaScript, run `second/gilt-driver build FILE --baseline REVIEWED
--target web --out web-app`. Node loads the module and runs its named
examples before publication. Import `web-app/program.mjs` in a separate
caller. Use `gilt-js-v2` values: booleans, Numbers for integers through
32 bits and BigInts for 64-bit integers. Integer arithmetic and conversions
check the declared width. Pass `Option` and `Result` as `[tag, payload]`
with `bool`, `u8` or `u64` payloads. Use `[0, 0n]` for `None`.
For total functions without `requires`, use `second/gilt-driver build
FILE --baseline REVIEWED --target wasm --out wasm-app`. Put `clang`,
`wasm-ld` and Node.js on `PATH`. The installed driver rejects `string`
signatures. It uses `WebAssembly.validate` before publication.
Instantiate `wasm-app/program.wasm` separately.
Pass `bool`, `u8` and `u16` as `i32` and `u64` as `i64`. Pass tagged
values as two arguments. The driver reports startup as `not-run`.
For one Linux x86-64 export, use `second/gilt-driver build FILE --baseline
REVIEWED --emit object --out lib`. Link `lib/program.o` using `lib/program.h`.
The direct backend accepts `u8` or `bool` identities and literals of the
same type. Only `u8` accepts `requires x > N;` with a byte literal below 255.
An `Option` or `Result` identity can carry `bool`, `u8` or `u64` without
`requires`. Test the ABI with a separate caller. The build proves the
source and records both file hashes without running the object.
For one or more functions with the same restrictions, use
`second/gilt-driver build FILE --baseline REVIEWED --emit staticlib --out lib`.
Include `lib/program.h` and link `lib/libprogram.a` after the caller objects.
The linker selects one archive member per referenced function.
With `ld` on PATH, `--emit sharedlib` exports the same functions in
`libprogram.so`. Check `gilt_abi_version() == 1` before calling `gilt_v1_*`.
For runtime checks alone, use `second/gilt-driver runtime FILE --emit sharedlib --out lib`.
This C backend exports ABI version 2. Pass the word counts in `program.h`
to `gilt_v2_*`. Use `u8`, `u64`, booleans, records and variants
without contracts, generics or recursion.
For one Boolean function, set `GILT_REPLAY_PRODUCER_SHA256` as described
below and add `--require-replay proof.json` to require fresh replay.
If set, `GILT_REPLAY_CHECKER` must name an absolute executable path
with the same bytes as `gilt-driver`. Check `source_proof.diagnostics`
and `replay.error` in failed JSON build reports.
C startup runs the examples with empty input. For one Linux x86-64 direct
executable, set `GILT_TRANSLATION_CHECKER` to the absolute path of a reviewed
production gilt binary. Use `--backend direct --require-translation-validation`
to check all 256 inputs of a total single-argument `u8` function returning
`u8` or `bool`. Read `protocol` and `translation_trust` in the artifact.
`execution` stays `not-run`. The checker simulates one request per process.
`second/gilt-driver fmt examples/transfer.gilt --check` checks the
file without writing it. Omit `--check` to format it in place.
`second/gilt-driver init demo` creates an edition 1 project.
`second/gilt-driver check demo --jsonl` checks its source types. For a single
file, use `second/gilt-driver check demo/src/main.gilt --edition 1` or
`second/gilt-driver check --json demo/src/main.gilt`.
Use `second/gilt-driver test demo --list` to find example IDs.
`--exact ID` and `--filter TEXT` select candidate examples. The driver
still runs the trusted examples for each selected file. Retry failures
with `second/gilt-driver test demo --failed` after a completed run.
Each sample run checks only
the calls those examples make. `second/gilt-driver check demo/src/main.gilt --json`
enumerates `bool`, `u8`, `i8`, `u16`, `i16` and `Option<u8>` inputs
without running named examples. The limit
is 65,536 combinations per function before preconditions. Treat `inconclusive`
as incomplete. `second/gilt-driver test demo/src/main.gilt --json` also
runs the file's named examples. Read
`functions` for coverage and `tests_passed` for the example count.
Selectors and `--jsonl` run project examples only.
The standalone formatter refuses files with comments.
In an edition 1 project, run the installed stage's `gilt-driver check --json`
to check each source separately. With `--jsonl`, require a final summary
with exit 0. Use `second/gilt-driver check examples/transfer.gilt --edition 1`
to check one file. These checks cover types only. Use `gilt test --list`
to find `path::name` IDs. Select candidate tests with `--exact ID` or
`--filter TEXT`. The installed stage also runs separate `verify.examples`
cases. `gilt test --failed` retries failures from the last completed
selection. Read the selection counts before reporting scope.
Run `second/gilt-driver verify demo --jsonl` with Z3 to check formatting, types, lint,
examples and function proofs against the project's reviewed contract map.
Require project scope and a final summary with exit 0. A file or
subdirectory covers only a selection. With Git installed, add `--trusted-ref REF`
to check the manifest, contract map and trusted examples against a reviewed
commit. On Linux x86-64, run
`(cd demo && ../second/gilt-driver build --source src/main.gilt --backend direct --out app --json)`.
Use an exact project-relative file ID. Omit `--baseline`.
For a project with one source and one call-free Boolean function, add
`--require-replay proof.json`. Generate the certificate against that source's
entry in the reviewed contract map, encoded as compact JSON with sorted keys
and no trailing newline. Check `certificate_replay` for `passed`.
Add `--trusted-ref REF` to pin the reviewed inputs.
The installed stage verifies the whole project first. Check the `source`
and `scope` IDs in `verification.results` for `src/main.gilt` and `project`.
Use `project_inputs` to check the digests of the manifest, contract map,
trusted examples and all verified sources.
Project builds also accept `--trusted-ref REF`.
Use the Cargo build for other project commands and loop proofs.

For offline Linux native C builds with the Cargo compiler, add
`"dependencies":[{"name":"colors","path":"../colors"}]` to `gilt.json`.
Paths start at the declaring manifest. Use `import colors.channel.invert;`
inside `program` to call the public unsigned function `invert` in `channel`.
Use unsigned functions without contracts or recursion. A runtime module
can instead export `runtime copy(src, dest) { dest[0] = src[0]; }`.
Pass distinct caller variables and import services in the module that uses
them. Check with `gilt runtime app.gilt --check`. Inspect `dependency_graph`
after `gilt runtime app.gilt --out first`. Use `--review first/build.json`
with a new output directory to reject changes to transitive inputs.
Local imports support runtime checks only, without task tracing.

For the installed compiler with Node.js, add a `package` object to `gilt.json`:
`{"name":"shop","version":"1.0.0","exports":[{"module":"prices","symbols":["discount"]}]}`.
Run `gilt package api --json`. The `prices` module selects `prices.gilt`
under exactly one source root. Read public functions from `exports` and
contract helpers from `definitions`. Inspection checks types without proving
the contracts.

Use `gilt docs` to write `.gilt/docs/index.html` or `gilt docs --open`
to preview it with xdg-open. `gilt docs --json` returns the public API,
leading `//!` module prose and `///` lines attached to exported functions.
Leave one blank line after the module overview and none between `///`
and the function it describes.
Read `exports[id].proof.status` for each function. A successful preview
can include failed or incomplete proofs. Inline proofs use the current
contracts and require Z3.

Put guides in `guides/*.md`. Link to an export with
`[discount](#prices.discount)`. Use `gilt docs --include ../market` to
search both packages offline. Repeat `--include` for more packages.
Use `gilt docs --store DIR` to preview a new version against the primary
package's trusted releases. With `--json`, read `exports[id].introduced`
and `exports[id].history`. Check `removals` for exports dropped in this
version. Without a store, the preview omits these fields. Guide links to
`index.html#prices.discount` stay on the guide's release.
Share the versioned HTML link. Source links download the full module.
Copy the whole `.gilt/docs` directory. `--json` covers one package and
returns the original guide text under `guides`, keyed by project path.

Map public symbols to exact test IDs in `package.examples`, for example
`{"prices.discount":["src/prices.gilt::boundary"]}`. Use a same-file test
with numeric or Boolean literals. For release verification, indent
`(discount(50) == 50)` by four spaces on its own line inside the test.
Inspect `exports[id].examples` separately from the proof. A failed
example leaves its expectation intact and the preview exits with status 1.

Run `gilt docs --check` before release. It checks each exported module's
`//!` overview, each public function's `///` description, selected examples
and internal links without writing a preview. Add `--json` for diagnostics
with source byte ranges or manifest fields.

Use `gilt package baseline --store DIR --json` with Node.js and Z3 to read
the latest release and verify the whole candidate against its own contract
map. Keep the trusted store outside the project. The command checks for a
newer version or 1.0.0 with an explicit empty history. It neither publishes
the candidate nor checks compatibility. Keep exact review for ordinary edits.
Restore complete releases with their docs. gilt repeats verification on
the stored inputs and checks the recorded API and proof results.

Run `gilt package diff --store DIR --json` before editing the version.
Inspect `changes` and `minimum_version`. A completed major comparison
exits 0. Exit 3 blocks a version recommendation even if the report lists
a breaking change. For integer and boolean promises, check `witness.inputs`
and `witness.allowed_by`. An `allowed_result` shows what a contract permits.
The function body may never return that value.
An integer type change requires a major bump because typed callers need
an exact match. An `unsafe_contract` witness gives a hypothetical input
or result that prevents comparison.

Run `gilt package bump --store DIR --json` to apply the minimum version.
Check `updated` to see whether gilt changed `package.version` in `gilt.json`.
Repeating the command against the same release and candidate writes nothing.

Run `gilt package publish --store DIR --json` only with publisher approval.
The store owner reviews the baseline report and saves its `approval` value
in `DIR/NAME.publish` outside the project. Changed inputs or history require
fresh approval. Publication checks the version and docs before it replaces
the package directory with `flock` and GNU `mv --exchange --no-copy`.

To check an upgrade with the standalone compiler, run
`gilt package consumer candidate --store releases --workspace modules.json --locked 1.0.0 --baseline trusted.gilt --json`.
List the exact locked module first and the caller with `"imports":[0]` second.
Supply the reviewed caller source separately. Keep its contracts and tests
fixed. Read `locked`, `proposed` and `calls`. Exit 3 means incomplete coverage.
Success covers this workspace only. The package keeps its own `package.bump`.
An upgrade can fail when a called export disappears or changes type.

Use `second/gilt-driver prove examples/broken.gilt --json` to inspect a failure.
Standalone `prove` and single-file `build` report source errors with `source`, `start`,
`end` and `expression`. Slice the original bytes at `[start,end)`. Read
`counterexample` values as decimal strings keyed by parameter name. Check
the exit status first. A tool failure can leave stdout empty.

On Linux x86-64, `first/gilt-driver rebuild second --backend direct` builds the
complete standalone stage without external native build tools, Rust or
Python. It compares the regenerated C seed and scanner tables with the
installed copies and uses Z3 to prove the scanner rules. C bootstraps
and C rebuilds use `CC` or GCC, an assembler, a linker and GNU sed.
To move the stage to another Linux x86-64 host, copy the directory with
executable permissions intact. Check `second/gilt-driver build --list-targets`
there. Both `build` and `runtime` find `sha256sum` via `_CS_PATH`. Standalone
`obligation` replay looks up `sha256sum` on `PATH`.

With that stage and Z3, build into a new directory and check a debit:

```sh
second/gilt-driver build examples/transfer.gilt --baseline examples/transfer.contracts.json \
  --backend direct --out direct-transfer
printf '1 100 20 30 1\n' | direct-transfer/program
```

Expect `70`. Entry `1` debits 30 from 100 for an authorized transfer to
a recipient with 20. The build proves the source. This request checks one
executable result.

## Project commands

Check the installed compiler with `gilt --version`. Start a project with
`gilt init DIRECTORY`. Run commands inside that directory.
`gilt help --json` lists project options. The nearest `gilt.json` up to
the Git root defines edition 1. Its `sources` and `benchmarks` list
relative paths. Each `.gilt` file is a separate pure program.
Use `gilt workspace` for modules with imports.

If an explicit source path or project discovery finds a `.proof` file,
gilt rejects the command before reporting any source results. Rename the
file to `.gilt`, update references to that source and rerun the full
command. Keep `verify.proof` and the reviewed JSON contract values intact.

- `gilt check` checks types. `gilt test` runs examples. Neither proves
  contracts. An explicit file keeps the original exhaustive `check` and
  `test` behavior and JSON v1. Use `--edition 1` for project semantics
  on a file. New project options also select edition 1.
- `gilt --cli-version 2 check [path]` checks types only. Read the scope,
  policy and selected sources in human, `--json` or `--jsonl` output.
  To keep the enumeration of `gilt check src/main.gilt`, run
  `gilt exhaustive src/main.gilt`. Omit the path to enumerate project
  sources. In JSON and JSONL, `exhaustive` reports counterexample integers
  as decimal strings, including record fields and enum payloads. The original
  `check FILE --json` keeps these small integers as numbers.
  A domain above 65,536 inputs per function leaves the check
  incomplete with exit 3. Neither command runs examples or checks a baseline.
- `gilt --cli-version 2 prove [path]` checks each function symbolically
  without running examples or comparing a baseline. Inspect the contract,
  admission query and violation query for each function. Exit 3 means the
  proof is incomplete. Omit the path to check all project sources.
- `gilt --cli-version 2 test [path]` reports separate counts and failures
  for source tests and independent tests mapped by `verify.examples`.
  Select with `--exact expected.gilt::exact` or `--filter TEXT`. For a
  single file without a mapping, add `--examples FILE`. Keep `gilt test
  src/main.gilt` for legacy enumeration plus source tests.
- `gilt test --list` lists IDs such as `src/main.gilt::seven`. Select
  with `--exact ID`, `--filter TEXT` or `--failed`. The last option reads
  `.gilt/failed.json` from the last completed selection. `--show-output`
  prints the expression for each passing example. Scalar tests have no I/O.
- `gilt fmt --check` fails on differences. `--diff` previews them.
  Plain `fmt` checks the entire selection before replacing each changed
  file atomically. It preserves attached documentation and refuses ordinary
  notes. `gilt doc` prints module and function documentation.
- `gilt lint --deny-warnings` fails on contract warnings. Run
  `gilt explain missing-postcondition` for an example. Set
  `lint.denyImplementationComments` or `lint.denyComments` in the manifest
  to enforce a project policy.
- `gilt --cli-version 2 verify --trusted-ref REF [path]` requires a
  reviewed Git revision at either scope. Each selected project source
  needs a contract snapshot, a source test and independent tests in
  `verify.examples`. Check `scope`, `source` and skipped rows before
  reporting coverage. Keep the revision fixed while testing a patch.
  Independent tests can construct the source's named records. Keep
  declarations out of the test file. Follow `example-call` to the input
  and the source diagnostic to the failing expression.
  Exact contract matching is the default. Add `--allow-compatible` to
  compare changed promises against the source in that revision. Signatures
  and definitions used by contracts must stay fixed. Both policies report
  public layout changes and name direct callers in the candidate.
  Both resolve calls and local types against the reviewed source, even
  for old snapshots. If `review-required` reports an ambiguous `u16` or
  `u32` layout, check the original reviewed source. Never generate a
  replacement baseline from the candidate.
  A function named `invariant` requires induction.
  Keep `initial`, `invariant`, `admitted` and their helpers fixed.
  For exact review, add `--out DIR` with `--require-replay FILE` or
  `--backend direct --require-translation-validation` to require build
  evidence. Match `trusted_tree` and `source_sha256` on the artifact to
  `reviewed-source`. Use the compact, sorted contract entry without a
  trailing newline as the baseline for certificate generation.
  A successful comparison still requires proofs of the candidate and its callers.
- `gilt verify` checks formatting, types, lint, examples and Z3 proofs.
  `verify.proof` must be `required`. `verify.contracts` names a JSON
  object keyed by project-relative source paths. Each value is an
  independently reviewed `gilt baseline` snapshot. Protect this file
  and the manifest separately. `verify.denyWarnings` controls lint.
  A path limits the claim to that selection. `--changed-since REF`
  conservatively checks the full project and exempts existing notes
  under the comment policy. Verification never writes contracts.
  New projects also map each source to a separate file of trusted `test`
  declarations in `verify.examples`. Keep these examples independent of
  the candidate and its contracts. Include boundary cases derived from
  the requirement. Older projects can opt in by adding the map.
  `gilt verify --trusted-ref REF` checks that the manifest, contracts
  and selected trusted examples match the reviewed Git tree. Supply a
  trusted commit from outside the change under review.
- `gilt bench` measures named tests under `benchmarks`. Select with
  `--list`, `--exact ID` or `--filter TEXT`. The default interpreter
  checks contracts. `--target native` uses GCC. `--target wasm` needs
  Z3 and Node. Compiled timings include the call and clock overhead.
  A compiler can fold constant inputs. Each workload must return true
  before timing and on every iteration. Five warmups precede 30 samples.
  Method 2 buffers timings until the run ends. JSON keeps `warmups_ns`
  separate from `samples_ns`. Only samples count toward median and p95.
  For at least ten samples, `windows` compares the first and last halves,
  capped at 50 samples each. A difference alone cannot establish drift.
  Save a new run before comparing results from the earlier method.
  Set `--samples N`, `--save NEW_FILE` or `--compare FILE`. Compare
  matching test expressions, engines, operating systems and architectures
  on the same machine. Startup and compilation are excluded.

Project `--json` returns one schema v2 document. `--jsonl` ends with a
summary. Treat a missing summary as interrupted. Diagnostics use UTF-8 byte
ranges and one-based lines and columns. Counterexample integers are decimal
strings. Exit codes: 0 passed, 1 failed, 2 invalid request or configuration,
3 incomplete. An incomplete proof blocks verification.

## Comment policy

Agents must not add `//` implementation notes. Leave existing human notes
intact. Use `///` immediately above a function for its public behavior and
`//!` at the start of a file for the module's purpose. Never use either to
describe implementation steps, justify a workaround or suppress a diagnostic.
Express requirements as contracts and examples as executable `test` cases.

Run `gilt lint FILE... --deny-implementation-comments --changed-since HEAD`
before committing `.gilt` changes. Use the original base revision
after committing. Omit the revision to check entire files. The check compares
comment text and counts per file. It cannot infer authorship or judge prose.
Review new documentation for public relevance. This mode checks comments
only. Run the normal checks separately.

Use `gilt verify --reviewed-comments REF` or `gilt lint --reviewed-comments REF`
to require independent review of new documentation too. This rejects changes
to module or per-function documentation and new implementation notes.
Use a reviewed base commit. Never change it to approve your own additions.

## Check packet lengths and temperature adjustments

Save this as `packet.gilt`:

```gilt
fn packet(length: u16) -> Option<u8>
    ensures match result { None => (length > 255), Some(byte) => (byte == length) };
{
    if (length <= 255) { Some(convert<u8>(length)) } else { None }
}
```

Run `gilt exhaustive packet.gilt` and `gilt prove packet.gilt`. All 65,536
lengths are valid inputs. The result changes from `Some(255)` at 255 to
`None` at 256. Calling `convert<u8>` without the guard fails at 256.

A pure function may omit its body when the first postcondition is
`ensures result == expression;` and the expression never uses `result`.
Execution arithmetic and all other clauses still apply. Supply a body
for `decreases` or before previewing body edits. Keep independent examples
for the intended policy.

Save this as `adjust.gilt`:

```gilt
fn adjust(reading: i8, delta: i8) -> i8
    requires reading + delta >= -128 && reading + delta <= 127;
    ensures result == reading + delta;
```

Run `gilt exhaustive adjust.gilt` and `gilt prove adjust.gilt`. The
precondition admits 49,152 of 65,536 pairs. Adding 1 to -128 gives -127.
The guard excludes -128 plus -1. The contract can compute -129, but
the body must stay within the signed byte range.

In `.gilt` files, `gilt fmt` shortens `uint16`, `int8`,
`float32` and `float64` to `u16`, `i8`, `f32` and `f64` when those
names are free in the type scope. It keeps identifiers and `string`
unchanged. Hover over the type to see its range, precision or text
representation. Use `gilt fmt FILE --check` to check without writing.

## Convert a reading

Run `gilt samples reading.gilt`:

```gilt
fn whole(x: f64) -> i8 { convert<i8>(x) }
fn rounded(x: u32) -> f32 { convert<f32>(x) }
test boundary { whole(-128.75) == -128 && rounded(16777217) == 16777216.0 }
```

Conversion to an integer truncates toward zero and rejects nonfinite or
out-of-range results. Conversion to a float rounds to nearest with ties
to even. Changing precision preserves signed zero. Finite overflow fails
with `conversion-range`. Symbolic proofs, native C, JavaScript and Wasm
support conversions from `f32` or `f64` to `i8` or `u8` in function bodies.
Guard `i8` with `x > -129.0 && x < 128.0` and `u8` with
`x > -1.0 && x < 256.0`. Keep floating-point conversions out of contracts.

## Check a double-precision reading

Use `f64` or `float64` in pure signatures. Run `gilt samples reading.gilt`:

```gilt
fn increment(x: f64) -> f64 { x + 1.0 }
test exact { increment(16777216.0) == 16777217.0 }
test halfway { increment(9007199254740992.0) == 9007199254740992.0 }
```

Each operation rounds to binary64 with ties to even. Keep both operands
at the same precision. Use `gilt prove` to check a contract over all
binary64 inputs. A failure reports the input bits as 16 hexadecimal
digits. The native C runner accepts `{"type":"f64","bits":"0x4340000000000000"}`
for `9007199254740992.0`. The C shared library uses `double`.
JavaScript exports use `Number` for `f64`.

## Check a single-precision reading

Use `f32` in pure signatures. `float32` is an alias. Run this with
`gilt samples reading.gilt`:

```gilt
fn read(x: f32) -> f32 { x }
test halfway { read(16777216.0) + 1.0 == 16777216.0 }
test missing { (read(0.0) / 0.0).is_nan }
```

The call supplies the precision. Use a decimal point or exponent for `f32`
literals. Each `+`, `-`, `*` and `/` rounds to binary32 with ties to even.
Division by zero can produce infinity or NaN. Guard comparisons with
`x.is_finite` or check `x.is_infinite` and `x.is_nan` separately.
Use `gilt prove` for the full input domain. It checks binary32 rounding in
bodies and contracts. Read the `type` and `bits` fields of a counterexample
to distinguish the two signs of zero. Compare NaNs by classification.
Full-domain enumeration does not support `f32`.

The production compiler's native C runner accepts `{"type":"f32","bits":"0x80000000"}`
for negative zero. Use compact JSON with eight lowercase hex digits for `f32`
and sixteen for `f64`, including infinities and NaNs. The C shared library
uses `float` for `f32`.

The installed stage can prove and build `tests/fixtures/threshold.gilt`
and `tests/fixtures/threshold64.gilt`. Use `is_finite`, `+` and `>` with
whole decimal literals through `16777216.0` for `f32` or `9007199254740992.0`
for `f64`. Build with `--target native --backend c`. Pass and read each
floating-point value as its unsigned decimal bit pattern. In a function
body, use `convert<f64>(x)` to widen an `f32` or round an integer.
Guard `convert<f32>(x)` against finite overflow and `convert<u8>(x)` with
`x.is_finite && x > -1.0 && 256.0 > x`. Use an unsigned integer parameter
in `decreases`. Neither floating-point type can be the measure.

For `gilt build --target web`, pass exact binary32 numbers. Round external
readings with `Math.fround` first. The module checks host rounding on import
and rounds after each operation. Use `type` and hexadecimal `bits` for JSON
to preserve negative zero and nonfinite values.

## Run a named record example

Run `gilt samples examples/inventory_item.gilt` or
`stage/gilt-driver samples examples/inventory_item.gilt` to check that an
update preserves the SKU and the original count.
Declare `record Item { sku: u64, count: u8 }` before functions and tests. Construct
`Item { count: 5, sku: 300 }`, read `item.count` and return a copy with
`Item { count: 6, ..item }`. Supply each field once or copy the remaining
fields from the same record type. Fields accept scalars, records, enums,
`Option` and `Result`. Use `==` or `!=` to compare records of the same type.
Project `check` checks the types and project `test` runs the examples.
Use `gilt prove` for field relations such as `ensures result.count <= result.capacity;`.
Exhaustive checks multiply field counts and add case counts before applying
`requires`. Rust compiler baselines protect named types in signatures,
including nested fields, field order, case tags and concrete type arguments.
Keep the original baseline when previewing body edits. A field rename
requires review even if every caller was updated. The standalone compiler
supports `fmt`, `samples`, project `check` and project `test` for integer,
Boolean and nested record fields. Use the production compiler for record
proofs and baselines. ABI v1 does not support records.

On Linux x86-64 with GCC, use the production compiler to run
`gilt runtime examples/transfer_result.gilt --emit sharedlib --out lib`.
Check `gilt_abi_version() == 2` before calling `gilt_v2_transfer` from
`lib/program.h`. Pass four caller-owned `uint64_t` words and space for
three output words. Pass both exact word counts. Read the balances and
acceptance only on status 0. Pack fields in declaration order. For nested
unions, precede the payload with a zero-based tag and zero-fill to the
largest payload. Values occupy 1 to 1024 words. This runtime mode rejects
contracts and recursion. It provides no source proof or translation check.

## Handle missing values and errors

For interpreter checks, declare `enum InventoryError { Missing, Underflow(u8), Overflow(u8) }`
before the functions. Use a function argument or return type to select the
enum. Match each case once, with a fresh binding for each payload.
Run `gilt test examples/inventory-error.gilt` to check all 513 values.
Match payloads in `requires` and `ensures` to prove bounds on their fields.
With a standalone stage, run `stage/gilt-driver samples examples/inventory-error.gilt`
to check the two examples. Only the selected arm runs. Use the production
compiler for exhaustive checks and proofs. Native ABI v1 and workspace
imports do not support named enums.

In `gilt samples`, declare `record Entry<T> { value: T }`, `enum Lookup<T>
{ Found(T), Missing }` and `fn lookup<T>(e: Entry<T>) -> Lookup<T> { Found(e.value) }`.
Supply explicit arguments as in `lookup<u8>(Entry<u8> { value: 0 })`.
Do not assume `T` has fields or supports arithmetic. Keep generic functions
out of proofs, exports and standalone builds.
Set `GILT_SPECIALIZATION_LIMIT` to 1 through 256 to bound each expansion
pass. The compiler reports the chain that crosses the limit. Both passes
together can create at most 256 instances.

Both compilers accept `bool`, `u8`, `u16`, `u32` and `u64` in scalar signatures.
Use `byte` or `uint8` for `u8`, `uint16` for `u16`, `uint32` for `u32`
and `uint64` for `u64`. Run
`gilt fmt` to restore the short names. It keeps the alias when a record or
enum has the short name. Contract snapshots keep the alias when a layout
in the same review would otherwise have the same name. `boolean` is an identifier.
One `u16` input uses all 65,536 exhaustive assignments before preconditions
apply. Use `gilt prove` for larger domains. A contract can add one to 65535,
but guard `length + 1` with `length < 65535` in a `u16` body or when passing
the sum to a `u16` parameter. Use `gilt samples` for `u32` examples and
`gilt prove` for the full range of 0 through 4294967295. Production
native C, LLVM and direct Linux x86-64 executables
support both `u16` and `u32` in scalar functions.
Production `--target web` builds support all integer widths and checked
conversions. Use JavaScript `Number` through 32 bits and `BigInt` for 64
bits. Fractional and out-of-range arguments throw `TypeError`.

Use `convert<u8>(length)` to narrow an integer. Guard the conversion with
`length <= 255` for a `u16` input. The standalone compiler supports this
conversion in function bodies. Run `second/gilt-driver check packet.gilt` to check
all 65,536 lengths before a direct build. A negative signed input also needs a
lower bound. Run `gilt exhaustive examples/packet_length.gilt` and
`gilt prove examples/packet_length.gilt` to check the optional byte.
Conversions check the destination range in contracts too. Production native
C builds support conversions among all eight integer types. Run
`gilt native-check examples/packet_length.gilt --out packet-check` to compare
the compiled replies with the interpreter for all 65,536 lengths.

Both compilers accept `i8`, `i16`, `i32` and `i64`, also spelled
`int8`, `int16`, `int32` and `int64`. For standalone arithmetic with signed
integers or `u32`, use `--target native --backend c` and nonrecursive
scalar functions. Use `convert<T>(x)` to check an integer against the
destination range. In a body, `convert<i16>(-32768)` supplies the literal's
width. For `x: i8`, use `convert<i16>(x) + 1` to avoid overflow at 127.
In a contract, `convert<i16>(x + 1)` checks the mathematical sum.
`second/gilt-driver check tests/fixtures/adjust.gilt`
checks every pair of signed bytes. `gilt exhaustive` visits one `i16`
input in order from -32768 through 32767. Use `gilt prove` for functions
with `i32` or `i64` inputs. Each exceeds the exhaustive limit.
`gilt exhaustive` checks all 65,536 pairs of `i8` inputs before filtering.
Guard a sum with `requires x + y >= -128 && x + y <= 127;`. Write `-128`
directly. Negating that value in an executable expression overflows.
Division truncates toward zero. Guard `x / y` with
`requires y != 0 && (x != -128 || y != -1);`. For `x % y`, only exclude
zero divisors. `-128 % -1` yields zero.
`gilt prove` checks that each evaluated `i8` operation stays within range.
Contracts can compute `-x` even when `x` is -128. For a signed native
library on Linux x86-64, use `--backend c --emit sharedlib` for
scalar functions. Use `program.h` and pass signed arguments as `int64_t`.
The caller must satisfy preconditions. Check for status 0 before reading
the result.

Use `string` for immutable Unicode text in pure signatures. The name
`string` remains available for functions and variables. Run `gilt samples`
to check calls, branches and contracts on concrete inputs. `"😀"` equals
`"\u{1F600}"`. Equality does not normalize text. Use `s.scalar_count` for
Unicode scalars and `s.utf8_bytes` for UTF-8 bytes. Both return `u64` and
count embedded zeroes. Join strings with `a + b`. Use `s.slice(start, count)`
with a zero-based scalar index and scalar count, both `u64`. An empty slice
at the end succeeds. Overflow and out-of-range slices fail. Joins and slices
share a 1 MiB result budget per evaluation, including preconditions,
postconditions and nested calls. Use `\"`, `\\`, `\n`,
`\r`, `\t` and `\0` inside quotes. String inputs make `gilt exhaustive`
incomplete with `verification-limit`. `gilt prove` checks lengths and slice bounds. Guard a slice
with `requires start + count <= s.scalar_count;`. Each scalar occupies
one to four UTF-8 bytes. Check `s.utf8_bytes` for a byte limit. Proof
does not guarantee memory availability or the interpreter's allocation
budget. Replay stays inconclusive if the input strings exceed 1 MiB in total.
Use examples for content comparisons. For a native C shared library, pass
`gilt_utf8` with a readable byte pointer and UTF-8 byte length. Inputs are
borrowed during the call. On success, release each owned string result
with `gilt_utf8_release(&result)`. Status 1 includes malformed UTF-8,
2 means allocation failure or the 1 MiB call limit, and 3 includes a
slice outside the string. Failures leave the output unchanged.

Web builds exchange JavaScript strings without normalization and reject
lone surrogates. Pass scalar offsets and counts as `BigInt`. Concatenation
and slice results share a 1 MiB UTF-8 budget per exported call, including
nested calls. Exceeding it throws `RangeError`.

For Wasm strings, write UTF-8 into the first 1 MiB of exported `memory`.
Pass an `i32` offset and byte length. Read the returned `[offset, length]`
before calling `gilt_release(offset)` once. Up to eight results stay live.
Invalid ranges, malformed UTF-8 and exhaustion trap.

Use `Option<T>` for `None` or `Some(value)` and `Result<T, E>` for `Ok(value)`
or `Err(error)`. For native ABI v1 use `bool`, `u8` or `u64` payloads.
In proofs and examples, nest values such as `Option<Result<Item, InventoryError>>`.
Keep layouts acyclic. Named enums and nested unions compare by case and
payload with `==` and `!=`. Use `match` for scalar unions. Construct
values where a function return or argument supplies the union type. Inspect
them with `match` in bodies, contracts and tests. Write both cases exactly
once and give each payload a fresh name scoped to its arm.

```text
fn next(x: u8) -> Option<u8>
    ensures match result { None => x == 255, Some(n) => n == x + 1 };
{
    if x == 255 { None } else { Some(x + 1) }
}
```

For a direct tail call, write `decreases n;` after the contracts. Use scalar
parameters and a scalar result. The Rust compiler can test and prove calls
with `n` of type `u8`, `u16`, `u32` or `u64`. Signed measures are invalid.
Return the self call directly in one branch of the outer `if`. Prove the base case
and show the next arguments satisfy `requires` with a smaller `n`.
Both proof modes rely on the recursive `ensures`. Keep reviewed contracts
fixed when repairing an implementation. Try `gilt prove examples/tail.gilt`.

`Option<bool>` has three inputs: `None`, `Some(false)` and `Some(true)`.
`Option<u8>` has 257 inputs. Two optional bytes exceed the exhaustive
limit. Use `gilt prove` for that domain. Counterexamples report `case` and
`payload`, with `null` for `None`.
Add the two payload counts for `Result`. Check every `Ok` before `Err`,
with each payload in ascending order. `Result<bool,bool>` has four inputs:
`Ok(false)`, `Ok(true)`, `Err(false)` and `Err(true)`.

Native arguments and results use two decimal fields, tag then payload.
JavaScript uses `[tag, payload]` with a numeric tag and the selected case's
payload type. Wasm uses an `i32` tag and an `i64` payload if either case holds an
`i64` or `u64`, otherwise `i32`. Sign-extend signed payloads and zero-extend
unsigned ones. Tag 0 means `None` or `Ok`, tag 1 means `Some` or
`Err`. Supply zero for the empty payload, `0n` in JavaScript.

With the installed compiler, use `gilt runtime input.gilt --emit module --out modules`
for pure functions that both targets accept. This needs Node.js, Clang with
Wasm multivalue support and `wasm-ld`. For named records, use the production
compiler. Run `gilt runtime examples/transfer_result.gilt --emit module --out modules`
to export `program.mjs` and `program.wasm` together. This mode checks
inputs and arithmetic at runtime. It rejects contracts, generic functions and recursion
and provides no source proof or translation validation.
`gilt-js-v2` uses exact field names and `number` for bytes, including
record fields and case payloads. `gilt-js-v1` used `bigint` for bytes.
`gilt-wasm-v1` uses declaration order. JavaScript pairs carry the selected payload. Wasm named
enums and nested tagged types reserve slots for all payloads after the
tag. Zero the inactive slots. Cases start at tag zero in declaration
order. Read unsigned `i64` results with `BigInt.asUintN(64, value)`.

For a local transfer release, follow `site/src/content/docs/agent-review.md`.
Run `python3 scripts/release_transfer.py` from a trusted checkout with the
reviewer's build manifest digests and one `--require` per target. For example,
`--require web=execution,source_proof` requires JavaScript samples and
the separate source proof. Record transfers lack certificate replay and
translation validation. Requiring either blocks publication.

## Replay search responses

Run `gilt history examples/search-history.gilt --json` with the production
compiler. It checks `publish` and `keep_active` on responses reachable
within four events. Read `history` in order and inspect `diagnostic` for
the failing inputs. A pass covers only the reported event domains and
depth. It cannot establish induction, fairness or eventual completion.

## Browser views

In the source checkout, run `scripts/dev build stage` once. With Node.js
and Z3 available, use `scripts/gilt-web` in place of `gilt` for web-only
`build` and `baseline` commands with `--view`. Set `GILT_DRIVER` to the
absolute path of another stage's `gilt-driver` to select it.

Append `--view views.gilt` to `gilt build` for a scalar source when the
selected targets include `web`. Each declaration exports a function that takes a DOM
element followed by the policy arguments and returns the policy result.

```gilt
view render_sort = next_sort aria_sort ["", "ascending", "descending"];
view render_status = enabled text ["Off", "On"];
```

`text` writes `textContent`. `aria_sort` removes the attribute for an
empty label. Both index a list of quoted ASCII labels by a `u8` or a bool
with false first. A missing label throws before the DOM changes. Boolean
policies also support `hidden` and `aria_pressed` without a list. The source
proof covers the policy. Check the labels and DOM effects separately.

In a web-only build, group form fields in one view:

```gilt
view search = { query: value, busy: disabled, title: text, notice: status };
```

Pass a record of DOM elements to `search(nodes)` to read the four fields.
Use a text input or textarea for `query`, a button for `busy` and separate
paragraphs for `title` and `notice`. To update them together, call
`search(nodes, {query: "東京", busy: true, title: "Results", notice: "Loading"})`.
The view checks every target and value before writing. `disabled` takes a
boolean. `value`, `text` and `status` take Unicode scalar strings.
`text` and `status` write `textContent`. `status` also sets `role="status"`.
Give the paragraph this role in the initial markup so assistive technology
can observe the first update.

To display a decoded list, declare its decoder before the view. Use the
same field name in both declarations and select a required, non-null string.

```gilt
json page = { results: list(20, { title: string, id: u8 }) };
view show = { results: list(page, title), notice: status };
```

```js
import {page, show} from "./app/program.mjs";
const nodes = {results: document.createElement("ul"), notice: document.createElement("p")};
const {results} = page('{"results":[{"title":"<img src=x>","id":1}]}');
show(nodes, {results, notice: "Found one result"});
console.log(show(nodes).results[0]);
```

This prints `<img src=x>`. Use an HTML `ul` or `ol`. `show(nodes)` reads
the current text of each direct `li` child in order. It returns an array
of labels for `results`. Reads reject other child elements, invalid Unicode
and values that exceed the declared list or label limits.

To write, pass the original decoded array. Each `li` gets a text node.
An empty decoded array clears the list. An invalid target or value leaves
the previous list in place.

Declare event bindings in a separate web view. Use `input allow` because
the browser fires `input` after the edit and cannot cancel it. Choose
`allow` or `prevent` for each submit, click or cancel action.

```gilt
view mount = { query: input allow, search: submit prevent, retry: click allow, stop: cancel prevent };
```

Pass a text input or textarea, a form and two buttons under those names.
`submit` handles Enter and the form's submit button. `click` and `cancel`
handle button clicks. `cancel` calls your cancellation handler. Use
`type="button"` for retry to avoid submitting the form twice.

```js
const dispose = mount(nodes, {
  query: (value, signal) => console.log(value),
  search: signal => request(nodes.query.value, signal),
  retry: signal => request(nodes.query.value, signal),
  stop: signal => cancelRequest()
});
```

`input` passes a Unicode scalar string before the mount's `AbortSignal`.
Call `dispose()` on unmount. Mounting the same view again on any shared
target also removes the old listeners and aborts their signal. Check
`signal.aborted` before publishing asynchronous results. A cancel click
leaves the view mounted so the user can retry.

To reset a form on mount, call `mount.withView(nodes, handlers, show, values)`
with a form view and its initial values. If registration or form validation
fails, the previous listeners and displayed values stay in place.

For a web-only build, put these declarations in `bindings.gilt`:

```gilt
string join = concat;
string same = equal;
string count = length;
string part = slice;
```

```sh
gilt build examples/transfer.gilt --baseline examples/transfer.contracts.json \
  --target web --view bindings.gilt --out app
node --input-type=module -e 'import {join,same} from "./app/program.mjs";
  console.log(same(join("e", "\u0301\0🦊"), "e\u0301\0🦊"))'
```

This prints `true`. `join` and `same` take two JavaScript strings. All four
exports throw `TypeError` for wrong argument types, wrong argument counts or
unpaired surrogates. `concat` preserves
empty strings and embedded zeroes. `equal` compares Unicode scalar sequences
without normalization, so `"é"` and `"e\u0301"` differ. The manifest lists
these exports under `runtime_only_strings`. The proof covers the scalar
policy alone.

`count(text)` returns a `bigint` in Unicode scalars. `part(text, start, end)`
uses zero-based `bigint` scalar indices and excludes `end`. It throws
`RangeError` unless `0 <= start <= end <= count(text)`. A combining mark
counts separately, and a UTF-16 surrogate pair counts once.

To prove a two-scalar limit, save this policy as `policy.gilt`:

```gilt
fn fits(n: u64) -> bool ensures result == (n <= 2); { n < 3 }
```

```sh
gilt baseline policy.gilt --out base
gilt build policy.gilt --baseline base --target web --view bindings.gilt --out limit
node --input-type=module -e 'import {count,part,fits} from "./limit/program.mjs";
  const text = "🦊e\u0301";
  console.log(fits(count(text)), part(text, 0n, 1n))'
```

This prints `false 🦊`. The solver checks `fits` for every `u64`. Call the
string exports in JavaScript. They are unavailable in gilt contracts.

To decode a flat JSON object, add this declaration to the same web-only
bindings file before building:

```gilt
json decodeHit = { title: string, active: bool, rank: u8, id: u64 };
```

```js
import {decodeHit} from "./app/program.mjs";
const hit = decodeHit('{"title":"東京","active":true,"rank":2,"id":"18446744073709551615"}');
console.log(hit.rank === 2 && hit.id === 18446744073709551615n);
```

Pass the original JSON text so the decoder can detect duplicate keys.
Fields are required by default. Unknown keys, invalid JSON, unpaired surrogates
and type mismatches throw `TypeError` before the decoder returns a record.
Use a JSON integer literal from `0` through `255` for `u8`. Encode `u64`
as a decimal string from `"0"` through `"18446744073709551615"` with ASCII
digits, no sign and no leading zeroes. The decoder returns a `number` for
`u8` and a `bigint` for `u64`.
The example prints `true`. The returned record is frozen. The manifest lists
these decoders under `runtime_only_json`. The solver does not verify decoding.

To share a record with a Linux x86-64 C caller, save just the `decodeHit`
declaration in `hit.gilt`. Use the `fits` policy above. Create the baseline
once on the approved revision and keep it outside the candidate's control.

```sh
gilt baseline policy.gilt --view hit.gilt --out hit.contracts.json
gilt build policy.gilt --baseline hit.contracts.json --view hit.gilt --target web --out web-hit
gilt build policy.gilt --baseline hit.contracts.json --view hit.gilt --backend c --emit sharedlib --out native-hit
node --input-type=module -e 'import {decodeHit} from "./web-hit/program.mjs";
  console.log(decodeHit.encode({title:"東", rank:2, active:true, id:9007199254740993n}))'
```

Both encoders write compact JSON in sorted field order. The example prints
`{"active":true,"id":"9007199254740993","rank":2,"title":"東"}`.
Input and output each have a 1048576-byte UTF-8 limit.

When the web encoder rejects an unknown string key, its error path has
the form `$[@index#tag]`. Use
`Reflect.ownKeys(record)[index]` to find the key. The eight hex digits
help distinguish keys at the same index across records. Tags can collide.

Include `native-hit/program.h` and link `native-hit/libprogram.so`. Pass a
`gilt_utf8` and a pointer to an empty `gilt_json_record_decodeHit` to
`gilt_json_decode_decodeHit`. Check the returned `gilt_json_error.reason`
before reading the record. A null reason means success. On failure, `path`
identifies the field. For unknown keys, `$[@start:end]` gives the byte range
of the quoted key, excluding `end`. Native field names allow up to 253 bytes.

Read `field_id.number` as `uint64_t` and `field_title.text` as borrowed
UTF-8. Each field's `state` is `GILT_VALUE`, `GILT_NULL` or `GILT_MISSING`.
Pass the record pointer and an empty `gilt_utf8` output pointer to
`gilt_json_encode_decodeHit`. Both calls leave outputs unchanged on failure.
Release the encoded output with `gilt_utf8_release` and the decoded record
with `gilt_json_release_decodeHit`. The native bindings file accepts only `json`
declarations and requires a baseline created with `--view`.

Use `list` to bound the number of records and `string` with a limit to
bound Unicode scalars. For example, add this declaration before building:

```gilt
json decodePage = { results: list(3, { title: optional nullable string(2) }) };
```

To review both decoders and the policy together, run the first command on
the approved revision. Keep `web.contracts.json` outside the candidate's
control. Run the second command on each candidate with the same snapshot.

```sh
gilt baseline policy.gilt --view bindings.gilt --out web.contracts.json
gilt build policy.gilt --baseline web.contracts.json --target web --view bindings.gilt --out app
```

The web build checks decoder names, nested fields, types, declared limits,
optionality and nullability alongside the scalar contracts. It rejects a
missing view. A baseline created without `--view` checks only the scalar
contracts. Use a scalar baseline for `gilt prove`.

```js
import {decodePage} from "./app/program.mjs";
const {results} = decodePage('{"results":[{},{"title":null},{"title":""}]}');
console.log(Object.hasOwn(results[0], "title"), results[1].title, results[2].title.length);
```

This prints `false null 0`. `optional` allows an absent field. `nullable`
allows an explicit `null`. Use both in that order to allow either. An empty
string or list stays empty. The decoder freezes each list and record.
`decodePage.encode({results: [{}, {title: null}, {title: ""}]})` produces
the same compact JSON as the input above.

In C, check `page.field_results.state` before reading the list. For
`GILT_VALUE`, `page.field_results.len` counts records. Use
`const gilt_json_item_decodePage_results *rows = page.field_results.items;`
and read `rows[i].field_title` for each index below that count. Item type
names join the decoder and list field names with underscores. Choose distinct
names so two paths never produce the same type name. List storage belongs
to the decoded page. Call `gilt_json_release_decodePage(&page)` once after
the last use. Both decoders enforce a 64 MiB list budget per input.
Each nonempty list uses 16 bytes plus 48 bytes per declared field per
reserved row. Capacity starts at one and doubles up to the list bound.
Missing fields count toward this budget. Native field names can use at
most 253 bytes.

Limits range from 1 through 1048576. A declaration can nest up to four
lists. The decoder accepts at most 1048576 UTF-8 bytes, including whitespace.
On failure, inspect the `TypeError` fields `path`, `expected` and `reason`.
For example, a second result with a three-scalar title fails at
`$.results[1].title` with `string` and `scalar limit exceeded`.
For any unknown key, the path gives the
key's position in the input. For example, `$.results[0][@27:94]` identifies
the quoted key at `input.slice(27, 94)`.

## Incremental type checks

Run `gilt workspace modules.json` with a manifest such as
`[{"file":"a.gilt"},{"file":"b.gilt","imports":[0]}]`. Paths are relative
to the manifest. Each import names an earlier module by zero-based index.
Read the initial JSON line, then write one JSON array of changed indices
per line and read one reply. Notify every changed file. Restart after
changing the manifest. `errors` maps module indices to diagnostics.
Only direct signatures cross modules. The service never proves contracts.
The installed standalone stage accepts the same notifications. `checked`
counts modules rechecked for this reply. A body edit that preserves the
signature requires no caller checks. For a single check, run
`second/gilt-driver workspace modules.json </dev/null`. Require `typechecked: true`
and exit 0.

## Verify an open document

For pure functions, `second/gilt-driver lsp` checks one document at a time
and supports document symbols and hover. Definitions, references and rename
follow parameters, match bindings and direct imports in `modules.json`.
In a `gilt.json` project, rename edits the open source revision and protects
contracts and examples listed in either the saved or open manifest.
For runtime programs, navigation and rename support `let` locals, `bytes`
buffers and scoped slices. Rename rejects edits that change a binding.
Send the full text with an increasing version on each edit. Formatting uses
the same subset as `second/gilt-driver fmt`. Use the Cargo compiler for
`gilt/verify` and runtime programs outside this subset.

Start `gilt lsp` over stdio for `.gilt`. Send full documents
on change. Use the negotiated UTF-8, UTF-16 or UTF-32 positions. The default
is UTF-16. Use definition and references for parameters, match bindings,
runtime locals and direct imports in `modules.json`. Edition 1 sources
remain independent. Check `prepareRename` before requesting edits and
reject stale document versions. Workspace rename requires all affected
files open, `workspace.workspaceEdit.documentChanges` and `failureHandling`
set to `transactional` or `textOnlyTransactional`. Review contract changes
separately.

The server publishes syntax and type diagnostics on open and edit. Check
`capabilities.experimental.giltVerify` before requesting a proof. To prove
the functions in an unsaved document, send a `gilt/verify` request with
`{"textDocument":{"uri":"file:///example.gilt","version":2},"proofMode":"inline"}`.
Use the open document's exact version. The default mode is `inline`.
Use `modular` to check calls against their contracts.

Only `status: "proved"` establishes a proof. `checked` means there were
no functions to prove. Read `report.diagnostics` for failures and incomplete
proofs. In an edition 1 project, `protection: "project"` checks the
document against its saved contract. `report.baseline_sha256` identifies
the selected contract. Save the manifest and trusted inputs before you
verify. Missing or unsaved project inputs block the proof. Other documents
use `protection: "unprotected"`. A missing Z3 executable returns `blocked`
with diagnostic code `solver`. Navigation still works. `incomplete` means
the solver could not decide. Runtime programs and views are `unsupported`
by this request. The server proves only the document's
functions. It does not prove imported calls or run examples.

Keep only the latest request's result. Clear it on edit or close and
when `gilt/verificationInvalidated` names its `textDocument`. Changes to
imports, configuration or trusted inputs cancel a pending proof with
error `-32801`.

Use `result.diagnostics` for the expression, source range and related
contracts. Its `counterexample` keeps integers as decimal strings, including
`18446744073709551615`. A `contract-insufficient` diagnostic has no concrete
input to replay. Inspect the linked contracts before changing the caller.
When `result.replay.saved` is true, run `result.replay.argv` as an argument
list. Project replay uses `gilt verify src/main.gilt --json` with the
project's trusted contract. Standalone replay uses `gilt prove example.gilt
--json`. Both commands add `--modular` for modular proofs. The CLI also
runs examples. If the file differs on disk, save and verify again.

## Native programs with runtime checks

With the Cargo compiler, put `import std.v1.output;` at the start of `program`
to declare stdout access. Use `output.write(value);` or `output.print(value);`
as statements. Both accept unsigned numbers and printable ASCII literals.
Only `print` adds a newline. The build report lists `std.v1.output` in
`imports`. Pure functions, contracts and tests cannot call the service.
Legacy `write` and `print` still work without imports.

For bounded byte transfers on native C, declare `import std.v1.stream;`.
With `bytes data[64];`, bind `let r = stream.read(data,0,64);` for stdin.
Use `stream.write(data,0,r.count)` for stdout or `stream.write_error` for
stderr. Bind `stream.flush()` or `stream.flush_error()` to check a flush.
Check `.ok` and `.count` on each result. A short transfer continues until
completion, `.eof`, `.interrupted`, `.zero_progress`, `.permission_denied`,
`.timeout` or `.host_error`. An invalid range returns `.size_limit`.
`.offset` is the start plus `.count`, including partial progress.
Check `.stdin`, `.stdout` or `.stderr` and `.read`, `.write`, `.flush`
or `.close` to locate a failure. Writes flush earlier buffered output first.
`stream.close_input()`, `stream.close()` and `stream.close_error()` consume
the service's stdin, stdout and stderr handles respectively, even on failure.
Later calls return `.closed`. Legacy output stays open. Stream calls require a `let`
outside helpers, input readers and task scopes. Verification and task
tracing reject stream effects.

For UTF-8 stdin, declare `let points[64];` and bind
`let r = stream.read_utf8(points,64);` with `std.v1.stream`. Each call
reads up to the byte limit once. On `.ok`, process the first `.scalars`
Unicode scalar values, then read again until `.eof`. A split sequence can
yield zero scalars. `.count` counts bytes read this call. On `.invalid_data`,
`.offset` points to the sequence's first byte in stdin, starting at zero.
`.truncated` means EOF cut the sequence short. Do not mix UTF-8 reads with
`stream.read` or `read_lists`.

With the Cargo compiler on Linux, import `std.v1.store` and `std.v1.stream`
to prepare bytes for repeated writes. Bind `let b = store.create(capacity);`
and check `b.ok`. Bind each operation with `let` and check `ok` before
continuing. Use `store.append(b,data,start,size)` with fixed `bytes`,
`store.decimal(b,n)` for unsigned decimal and `store.hex(b,n)` for two
lowercase digits through 255. Failed appends preserve the message.
After `let end = store.seal(b);`, use `stream.write(b,0,end.count)` as
often as needed. Call `store.release(b)` to return the handle, allocation
and byte budget. Use serial native C without proof or task tracing.

For one trusted Linux C library, pin the dependency manifest SHA-256 in
the application's `trusted_native` map. Review the `bytes-v1` adapter,
library and `max_bytes` in `dependency_graph.packages` before building
with `--review`. Only that package's serial runtime blocks can bind
`native.open(size)`, `native.step(owner,op,input,start,n,output,offset,cap)`
and `native.close(owner)`. Use distinct fixed byte arrays. Check `.ok`
before reading `.count` and `.value` on a step. A failed step closes the
owner. Keep the published library beside `program`. The adapter and
library are trusted C code. Verification and task tracing reject these calls.

For a bounded native C file read, declare `import std.v1.file;`. With
`bytes data[64];`, bind `let r = file.read(1,data,64);`. Argument 1
selects the path. The call closes the file before returning. Use the first
`r.count` bytes as a complete file only when `r.ok` holds. Check `.missing`,
`.permission_denied`, `.size_limit`, `.interrupted`, `.timeout` or
`.host_error` on failure. The same execution restrictions apply as for
standard streams.

For larger regular files use `let r = file.read_at(1,data,pos,64);`.
Start at byte zero. On success process `r.count` bytes and continue at
`r.offset`. A short count means EOF. Each call reopens the path, so the
caller must keep the file stable across chunks.

`std.v1.file` needs the native C runtime. The Cargo compiler reports
`runtime-target` at the file call for `build --target web` and
`runtime --emit module`. `gilt lsp` checks the import without choosing a
target. For a browser, build the pure policy with `--target web --view`
and pass the input bytes from JavaScript. See `examples/reading` for an
offline comparison. The installed self-hosted compiler lacks `--view`.

For a runtime-only build, keep an independently reviewed `build.json` and
use `gilt runtime app.gilt --review trusted/build.json --out candidate`.
This pins the exact source, compiler, backend, ABI, verification mode,
baseline, imports, services and reported I/O limits before publication.
It does not prove host behavior. Mixed programs include legacy readers and
writers in the service report and check stdout before executing statements.
The limits describe compiler-built executables only.

When compiling generated C, set `GILT_IO_HANDLES`, `GILT_IO_ALLOCATIONS`,
`GILT_IO_PENDING_BYTES` or `GILT_IO_TRANSFERS` to cap file and HTTP requests.
Each call reserves its resources until cleanup. HTTP reserves the sum of
the header and decoded body limits. An unavailable reservation returns
`.size_limit` with zero progress. The limits exclude libcurl internals.

After validation, bind `let r = file.replace(1,data,n);` to publish the
first `n` bytes or use `file.create(1,data,n)` to reject an existing name
with `.exists`. Use a trusted local directory with atomic rename, hard
links and directory sync. Both calls stage, sync and close before
publication. Check `.ok` first. If `.uncertain` holds, inspect the file
before retrying. With `.published`, the new bytes became visible but
crash durability is uncertain. Without it, `rename` reported `EIO` and
the replacement may already have taken effect.
Other failures preserve the old report. `.count` measures staged bytes.
Check `.open`, `.write`, `.flush`, `.close` or `.commit` for the failure.
File operations exclude task recording and replay.

For native C programs, declare `import std.v1.clock;` alongside other
imports. Bind each reading with `let`: `let now = clock.wall_ns();` gives
unsigned Unix nanoseconds. `clock.monotonic_ns()` uses a separate host
origin. Both preserve nanoseconds at the host's resolution. Pass time to
pure policies as a `u64` input. Clock calls cannot appear in pure expressions,
helpers or verified programs. Before executing statements, the runtime
checks each clock the program uses. Deadlines require only the monotonic clock.

Create one deadline per request with `let end = clock.deadline_ns(1000000);`.
Reuse `let left = clock.remaining_ns(end);` at each stage. The result is
zero at expiry and thereafter. A clock failure or overflow stops execution
with status 2.

For plaintext TCP on Linux, use the Cargo compiler's native C backend.
Import `std.v1.tcp` and `std.v1.clock`. With `bytes data[64];` and
deadlines from `clock.deadline_ns`, bind `let peer = tcp.connect(1,port,end);`.
Argument 1 must be a numeric IPv4 or IPv6 address. Use ports 1 through
65535. On `peer.ok`, bind `let sent = tcp.write(peer,data,0,64,until);`
and `let done = tcp.close(peer);`. Check both outcomes. Even on failure,
`sent.count` gives the prefix accepted locally. A timeout can include
the entire range if the final write finished late. Each write starts at the
specified offset. TCP never reconnects. Calls require serial execution
outside readers, proof, task scopes and tracing.

To replay a sealed `std.v1.store` owner, bind
`let sent = tcp.write(peer,frame,0,sealed.count,until);`. Each call borrows
the requested range without charging the store's bytes twice. Unsealed
or released owners and out-of-bounds ranges return `invalid_data` before
any write. Short writes share the original deadline.

For a Linux memory file, use `let frame = store.memfd(capacity);` with the
same append, seal, write and release calls. Budget the capacity plus up to
65536 bytes for buffering. A failed initial seal releases the owner. TCP
uses `sendfile` and continues at the first unsent byte if the kernel lacks
support. `sent.sendfile_count` is the part of `sent.count` accepted through
`sendfile`. Create a fresh deadline before each pass that needs its own
time limit.

For a bounded GET, import `std.v1.http` and `std.v1.clock`. With
`bytes data[64];` and a deadline `end`, bind
`let r = http.get(1,data,64,4096,250,end);`. Pass a trusted `https://` URL
without embedded credentials as argument 1. Libcurl checks the certificate
and hostname. A failed check returns `transport_error`. Cleartext requires
`http://127.0.0.1:PORT/path`. The limits are decoded body
bytes, header bytes and connection milliseconds. One deadline covers the
whole call. Use the first `r.count` bytes only on `r.ok`. Check `r.status`
on `r.status_error`. Other failures include `transport_error`, `invalid_data`,
`size_limit` and `timeout`. The native C backend needs libcurl with gzip
support. The call runs serially without proxies, redirects or retries.

Directly in a native task scope, use
`http.get h(1,move(data),64,4096,250,end);` with a byte buffer.
`let s = poll(h);` reports pending `0`, ready for join `2`, cancellation
pending cleanup `3`, limit `4`, failure `5` or timeout `6`.
`cancel(h);` blocks publication even if the response is ready. It cannot
undo a GET the server received. `let r = join(h,out);` waits for cleanup
and replaces the byte buffer `out` only on success `1`. Other results
are `3` through `6`. Join handles the result. Scope exit waits for unjoined
requests. An unjoined limit or failure
reports `failed`, a timeout reports `expired`, and both cancel siblings.
Each request
holds a `GILT_IO_TRANSFERS` slot until cleanup. The default is one.
Scoped GETs share a separate host pool with up to `GILT_TASK_WORKERS`
workers and `GILT_TASK_QUEUE` waiting requests. To overlap two GETs, set
workers, transfers, handles and allocations to at least two and reserve
space for both requests. Use a thread-safe libcurl with asynchronous DNS.

Declare up to 64 parameterless helpers after the imports and before the
first statement: `fn ready() { output.print("ready"); } ready();`.
Helpers can use `if`, `assert`, versioned output and earlier helpers.
Verification checks each called helper independently for all numeric
arguments. Both native backends check for writable stdout before any
statement if any call path uses the service, including conditional paths.
Unused helpers add no requirement. Check `required_services` in the report.
Use the C backend for helper calls. Modules and shared libraries reject
calls that require stdout.

With the Cargo compiler and the default `gilt runtime` backend, use
`scope { spawn h(x = 40) { return x + 2; } let n = join(h); print(n); }`
inside `program`. It prints `42`. Spawn copies a scalar input into a child.
The child can print, write or assert before returning one `u64`. Use
`spawn` and `let name = join(handle);` directly in the scope. A handle
cannot leave the scope or be joined twice. The single worker runs a
child at join. Inside a child, `yield;` runs the oldest pending sibling.
Use `cancel(h);` directly in the scope before join to stop a pending
child. Completed results survive cancellation. Joining a cancelled
child raises `task cancelled`.
Fallthrough and `return;` drain pending children in creation order.
The first runtime error cancels pending and suspended children. The
program reports the error and each outcome in spawn order on stderr.
Child assertion failures include the expression and any `arg` values
read directly in it. The program
then exits with status 2. Active scopes share a limit of 64 children.
Keep scopes and input readers separate. Task scopes reject `--verify`.
The direct backend and both standalone runtime backends reject task
scopes before publication. Both standalone backends report the first
unsupported token and its byte range. `gilt lsp` marks a repeated join at the second
handle. Reuse the first result. For browser search, use the event loop
adapter and pure policies in `examples/browser-search`. The native demo
uses a separate HTTP pool. See its README for both checks.

Compile generated C with `gcc -DGILT_TASK_QUEUE=2 out/program.c -o limited`
to allow two pending children or waiting sends in total. `GILT_TASK_LIMIT`
counts live children and `GILT_TASK_DEPTH` counts nested scopes. Each of
these three limits defaults to 64 and accepts 1 through 64. Use
`GILT_TASK_BYTES` to cap the total capacity of owned child inputs, waiting
sends and unread channel items within the program budget. Excess spawns
and scopes fail with status 2. Receive and cleanup need no queue space.
Children yield between batches of 64 statements before `return`. Set
`GILT_TASK_BATCH` to a positive size to change this. Explicit `yield;`
restarts the count. A yield runs the oldest pending sibling in the same
scope. The caller resumes when that sibling finishes, even if the sibling
yields to other children first.

For native parallel execution, compile with
`gcc -pthread -DGILT_TASK_WORKERS=2 out/program.c -o children`.
The limit includes the caller and accepts 1 through 64. The default is
1. With multiple workers, joining a pending child or leaving a scope
runs all pending siblings in that scope before the parent resumes.
Child output can interleave. Workers park sends to full channels and
return to the pool. Receive can dispatch queued sends on that channel
without running unrelated children. After a
failure, running siblings stop at yield or return before the parent
releases inputs. Recording and replay use one worker.

Use `spawn h(x = move(packet)) { x[0] = 42; return x[0]; }` to transfer
a byte buffer without copying it. The parent loses access at spawn.
The runtime releases the buffer when the child finishes, fails or is
cancelled. Use `share(packet)` for read-only access to a byte buffer,
`bytes` array or shared byte slice. Finish all readers with `join`,
`cancel` or scope exit before changing any possible owner. End exclusive
slice uses before a join or scope exit that can run a child.

For named task inputs, declare `record Item { data: buffer, add: u64 }`
and `enum Job { Send(Item) }` at program scope. Construct
`let job = Send(Item { data: move(packet), add: 2 });` before spawning
`spawn h(Send(Item { data: x, add: n }) = move(job)) { return x[0] + n; }`.
Use `shared` fields for `share` and `buffer` fields for `move`. Construction
copies scalar values and starts each borrow or move. Match every constructor
and field by name with fresh bindings. Inline constructors also work at spawn.

Directly in a scope, use `channel q[1]; send h(q, move(packet));`.
Capacity is a literal from 1 to 64. Each send uses a child slot. A full
channel suspends the sender. `let s = poll(h);` reports pending `0`,
accepted `1`, closed `2`, cancelled `3` or refused by a scheduler limit `4`.
`let r = receive(q, out);`
replaces a live byte buffer with the oldest accepted value on `1`.
It returns `0` when empty and open. After `close(q);`, drain accepted
buffers until `receive` returns `2`. Use
`let s = join(h, out);` once to recover a rejected buffer. Joining
a pending send withdraws it and returns `4`. Acceptance leaves `out`
unchanged on join. The first decision wins, including `cancel(h);`.
Task traces record the first `close` on each channel even when no sender
is waiting. Record a new trace if an older recording omitted a close.

Import `std.v1.clock` and use `let end = clock.deadline_ns(1000000000);`
then `scope(end) { spawn h(x = 1) { yield; return x; } }` for a one-second
deadline. A nested scope must supply or inherit a deadline. The earliest
deadline applies. Keep output outside timed scopes, including calls through
helpers. At a cooperative checkpoint, `deadline expired` stops pending
and suspended work. Expired children report `expired` on stderr. On failure
in a timed scope, diagnostics and buffered output share a 100 ms limit.
Blocked output can be lost. The program exits with status 2.

For cooperative task tests, compile the generated C with
`gcc -DGILT_TASK_TRACE=256 out/program.c -o traced`. Run
`GILT_TASK_RECORD=run.trace ./traced` with a new file, then
`GILT_TASK_REPLAY=run.trace ./traced` with the same inputs. Replay uses
recorded clock readings and stdout outcomes without repeating writes.
Diagnostics use the trace's task IDs across scopes and still go to stderr.
Replay checks runtime failure reasons. With `GILT_TASK_TRACE` defined,
the C compiler rejects `std.v1.store` and `std.v1.tcp` calls and local
package imports. Recording and replay reject file and document input,
live `std.v1.http`, `std.v1.stream`, `read_lists` and `write_lists`
before opening the trace or running the program.
For scoped GET tests only, supply `GILT_TASK_HTTP` in both modes. Use
argument strings as response bodies. Script logical task IDs followed by
`s` for success, `t` for timeout, `f` for failure, `l` for limit or `a`
for release acknowledgement. For example, `1s1a0a` delivers task 1 and
acknowledges both tasks after the program cancels task 0. No request runs.
Task values and output bytes stay out of the trace. Replay reports the
first divergent event or rejects a trace that filled its buffer with status 3.

`files(1, 8)` requests eight OpenMP workers for independent files.
The second argument accepts 1 through 64. Each file has its own variables.
Workers can read outer variables. Writes to outer variables are errors.
With multiple workers, output order between files is unspecified and
each worker buffers one file's output. Use `files(1)` for serial traversal.

`files(1) { matching(2) { path; write(":"); print(line_number); } }`
walks regular files under argument 1 and prints one-based matching line
numbers. For one file use `matching(1,2)`. Patterns use PCRE2 byte syntax
and require its 8-bit development library at build time. `lines()` inside
`files` reads every line. `matches(2)` tests the current line.

`document(1) { json { json_emit; } }` loads a seekable file and prints
compact JSON. Each `json` block scans the document again. `json_kind`
values 1 through 12 denote object start, array start, key, string, number,
true, false, null, object end, array end, comma and colon. Keys and strings
provide decoded UTF-8 byte length `json_size` and FNV-1a `json_hash`.
`json_bits` holds the binary64 representation of a finite number. Nesting
is limited to 255. Invalid input can fail after partial output. File and
JSON operations are outside `--verify`. Use `wrapping_add(a,b)` only
when the intended sum is modulo 2^64.

Use `gilt runtime main.gilt --out NEW_DIRECTORY` for a standalone
`program { ... }` on Linux with GCC. Run `NEW_DIRECTORY/program`.
Without `--verify`, this command skips all source proofs, including
loop annotations. Runtime programs require the native backend.
With the Cargo compiler on Linux x86-64, add `--backend direct` before
`--out` to build without GCC. This supports numeric `arg`, mutable u64
values, checked arithmetic, comparisons, `&&`, `||`, `if`, `while`,
`assert`, fixed arrays, `bytes` buffers, decimal and literal `write` and
`print`, and raw `emit(value)`. Add `--verify` to prove the source with Z3.
Ordinary direct builds also support `arg_is` and `lines` with `length`
and `byte(i)`. Use the C backend for `find` and `emit;`.
Both modes check arguments, arithmetic, indices and byte values at runtime.
For the bootstrap language, run `second/gilt-driver runtime bootstrap/compiler.gilt
--backend c --out compiler` or choose `--backend direct` on Linux x86-64.
Run `compiler/program bootstrap/compiler.gilt c` to print the C translation.
Both backends support fixed u64 arrays, file input and raw byte output.
The standalone C backend can link one prebuilt native library. Replace
`ABSOLUTE_PATH` with the full path to `libwgpu_native.so`. Run
`second/gilt-driver runtime examples/wgpu_version.gilt --library ABSOLUTE_PATH --out probe`,
then `probe/program`. Declare `extern wgpuGetVersion() u32;` first inside
`program`, then assign `let version = wgpuGetVersion();`. Match the C header.
Only `uint32_t` results and arguments are supported. Pass scalar variables
or literals. External calls exclude `--verify` and the direct backend.
With Z3, run `second/gilt-driver runtime main.gilt --verify --baseline reviewed.gilt`
to check assignments, arithmetic, assertions and fixed array bounds.
For a `while` loop, give at least one `invariant` and a `decreases` expression.
The verifier checks the invariants on entry and after an arbitrary iteration.
It proves that the u64 measure strictly decreases on every iteration.
Try `second/gilt-driver runtime examples/array_fill.gilt --verify`.
Runtime verification labels solver arguments as abstract model values.
The driver does not run them. A loop invariant can admit states that
the program never reaches.
Use literal positive argument positions. The proof assumes valid u64 arguments.
Append `--out app` to build after verification. Both backends keep runtime
checks. In `app/build.json`, look for `source_proof.status` set to `passed`
and the reviewed file's `baseline_sha256`. `execution` stays `not-run`.
Without `--verify`, `source_proof.status` also stays `not-run`.
Standalone pure builds and direct runtime builds accept more than 64 KiB
of token text. Reviewed JSON can also exceed 64 KiB. Token and expression
tables grow on demand. Set `GILT_TOKEN_BYTES` to cap pure and runtime token
text on both backends, excluding whitespace and comments. `GILT_ARITHMETIC_WORDS` caps
mathematical integer storage during example execution. Both limits take
positive integers. Only the standalone direct runtime accepts `let a[];`
for a growing zeroed table outside loops.
Direct builds grow instruction and relocation tables on demand and can
emit executables larger than 128 KiB. If a runtime literal causes
`instruction storage exhausted`, split the output across shorter `write` calls.
Keep verified policies in separate files. The policy tools, formatter
and LSP currently accept only their existing dialects.

Use `let i = 0;` for mutable u64 values, `let a[16];` for zeroed fixed
arrays and `a[i] = i;` for assignment. Use `while i < 16 { ... }`,
`if condition { ... } else { ... }` and `assert(condition);`.
Comparisons produce 0 or 1. Arithmetic and indexing trap on invalid inputs.
Use `arg(1)` for an unsigned command argument, `arg_is(1, "text")` for
literal comparison and `lines(1) { ... }` to read the file named by
argument 1. Inside the reader, `length` excludes the final LF, `byte(i)`
reads one byte, `find(i, "text")` returns an offset or `length`, and
`emit;` copies the original line. `emit(value);` writes one raw byte and
requires a value from 0 through 255. `write(value);` and `print(value);`
accept numbers or printable ASCII literals without escapes. Only `print`
adds a newline. Test actual stdout and error exits independently.

## Prove a state invariant

Use the production compiler with Z3 for `gilt induction FILE --json`.
Define `initial(state)`, `invariant(state)` and `admitted(state, event)`
as Boolean functions and `step(state, event)` as the next state. Use
nonrecursive functions and `bool`, `u8`, `u16`, `u32` or `u64` states and events. Review the
predicates independently. The command trusts the policy in this file.

Require both `initial` and `step` to pass. Check the counterexample before
changing the invariant. A step can start in any invariant state, even one
no history reaches. Induction checks safety and preservation. It skips
examples and makes no fairness or eventual completion claim.

## Prove numeric loops

Run `gilt runtime main.gilt --verify` with Z3. Append `--out NEW_DIRECTORY`
to compile after the proof passes. Use numeric `arg(1)`, `arg(2)` and so
on with literal positive indices. The proof assumes valid u64 arguments.
File operations and string arguments are outside this subset.

Use `gilt runtime main.gilt --verify --baseline reviewed.gilt` for a repair
against a separate, trusted source. Only change the right side of existing
assignments that do not read `arg`. The check pins declarations, targets,
control flow, assertions, loop contracts and output expressions. It ignores
whitespace and comments. A proof still covers only the declared properties.

```gilt
program {
    let a[16];
    let i = 0;
    while i < 16
        invariant i <= 16;
        invariant forall j < i: a[j] == j;
        decreases 16 - i;
    {
        a[i] = i;
        i = i + 1;
    }
    assert(a[15] == 15);
}
```

Give each loop at least one invariant and one decreasing u64 measure.
State bounds before indexing. `forall j < limit` covers zero through
`limit - 1` and holds trivially for an empty range. Include facts about
every modified variable needed after the loop. The verifier checks entry,
one arbitrary iteration, strict decrease and exit. It checks the measure
after the final iteration too. Keep assertions independent of the body.
Never weaken an assertion to make a proof pass. An inconclusive solver
response blocks the verified build.

## Try faulty withdrawals

Run `gilt contract-alternatives review.gilt --examples cases.gilt --json`
with one reviewed `(balance: u64, amount: u64) -> u64` function and a
separate file of `test` declarations. The command replaces the body in
memory with zero, the unchanged balance and a withdrawal that skips amount
7. Check `contract` and `rejected_by` separately. A survivor passes both
checks. An incomplete attempt exits nonzero. Rejecting three bodies leaves
other implementations untested.

## Preview a body change

Hash the exact revision you read. Supply one expression per `--body`.
For example, if `le` must return `x <= y`, run:

```sh
sha=$(sha256sum policy.gilt | cut -d' ' -f1)
gilt preview policy.gilt --function le --baseline trusted.json \
  --expect "$sha" --body 'x < y' --body 'x > y' --body 'x <= y' --prove
```

Preview leaves the files unchanged. On `stale-source`, read the new source
and reconsider the edit. The JSON lists affected callers and zero-based
attempts. Each attempt replaces the original body. Read its diagnostic byte
offsets in that candidate. The top-level `start` and `end` refer to the
original body. Within one preview, the verifier can reuse an unchanged
admission query across body edits. A helper called by `requires` contributes
its implementation to that query.

Omit `--prove` for syntax, type and baseline checks. `proof-pending` means
the compiler skipped tests and proofs. With `--prove`, preview stops at the
first `verified` candidate. It keeps up to 16 failed inputs for this command.
`rejected-by-replay` means a previous input exposed a failure again. Only a
full proof against the baseline and passing tests can verify a candidate.
Apply the selected body, check its `candidate_sha256` and rerun `gilt prove`.

The standalone `gilt-driver preview` supports static checks only. Add
`--workspace modules.json` to check imports. Use the reviewed JSON baseline
for the edited file. `affected_modules` lists the file and its direct and
transitive importers. Each attempt reports a fresh `workspace` check and
leaves the files untouched. An invalid attempt sets exit 1 even when a
later body passes.

## Choose the check

For dynamic storage in the Cargo compiler's ordinary native runtime, declare
`budget(8);` once at program scope. Use `buffer b[2,8] { print(b[1]); }
else { print("refused"); }` for two zeroed bytes with capacity eight.
The budget covers all live buffer capacities. Index and slice by length.
After the last slice use, `let next = move(b);` transfers ownership.
Use `b = move(next);` to restore `b` before reading it again. The current
owner releases storage on block exit or return. For an independent copy
use `buffer other = copy(b) { other[0] = 1; } else { print("refused"); }`.
After the last slice use, `reserve(b,3) {} else { return; }` makes room
for three more bytes. `append(b,42) {} else { return; }` adds one byte.
If an append or indexed write traps on a value above 255, use the reported
byte offset to find the statement and check the reported value.
Growth charges both allocations during the copy. On refusal, `len(b)`,
`capacity(b)` and the bytes stay unchanged. `truncate(b,1);` keeps at most
one byte without reducing capacity.
In the `else` block of `buffer`, `reserve` or `append`, check `refusal()`
for `1` on invalid size or overflow, `2` on insufficient budget and `3`
on allocator failure.
Run `gilt runtime examples/packet_reuse.gilt --backend c --out reply`
and `./reply/program 1 17 42 91 8 9 0 | od -An -tu1`. Expect `42 17 59 0`.
The reader retries with one padding byte after the budget refuses nine.
On Linux x86-64, `--backend direct` also runs this reader. It supports
conditional slices of fixed and growable buffers. Use fixed `bytes` for
`--verify`. Use C for nested views, slice reassignment, `copy` and
`truncate`. Direct builds require literal argument positions in slice
bounds and conditions, including through `let` bindings. Use C for `arg(i)`
in those expressions. The installed standalone runtime accepts fixed `u64` arrays
on both backends. It rejects `bytes`, `slice` and `budget`. Its `--verify`
mode excludes growing tables, unannotated loops, quantified invariants,
file input and string arguments.
These limits apply to `.gilt` files.

For an ordered list, run `gilt runtime examples/inventory-list.gilt
--backend c --out inventory` with the Cargo compiler. Declare a record
with `u8` or `u64` fields inside `program`. Set `budget(bytes);` before
`list<Item> stock[item_limit] { ... }`. Count both allocations during
growth. `len(stock)` and `capacity(stock)` count items. Guard reads like
`stock[i].sku` with `i < len(stock)`. Use `append(stock, Item { ... })`,
`replace(stock, i, Item { ... })` and `remove(stock, i)` with success and
`else` blocks. A refused edit preserves the list. Select or reassign a
list slice only between lists of the same record type. Finish using the
slice before editing or moving either list. Lists require an unverified C build.

For native C host exchange, see `examples/inventory-lists.gilt`.
`read_lists(a, b) { ... } else { ... }` replaces distinct lists of the
same record type from one GL1 frame on stdin through EOF. Allow budget
for old and new rows together. Failure keeps all original lists.
`write_lists(b, a);` writes a frame to stdout in argument order.
See `docs/language.md` for the binary layout. Modules and shared
libraries reject these operations.

For integer keys, run `gilt runtime examples/inventory-map.gilt --backend c
--out inventory`. Use `map<Item> stock[item_limit] by sku` with the same
budget and slice rules as lists. `insert(stock, Item { ... })` requires a
new key. `lookup(stock, key) as item`, `replace(stock, Item { ... }) as old`
and `remove(stock, key) as old` bind a read-only copy of the previous record
on success. Handle failure with `else` on every operation. A stored zero
succeeds on lookup. Traverse `stock[i]` by position in ascending key order.

For text keys, run `gilt runtime examples/inventory-labels.gilt --backend c
--out labels` and `./labels/program`. Declare `label: string` and use
`by label`. Budget eight bytes per key. Pass a literal or a string key
field to `lookup` and `remove`. `write(stock[i].label)` preserves embedded
zeroes. Iteration compares Unicode scalars lexicographically without
normalization, so `"e\u{301}"` and `"é"` remain distinct.

In a runtime program, `bytes buf[256];` creates zeroed byte storage.
`slice part = buf[8,16] { part[0] = 255; }` borrows 16 bytes exclusively
at offset 8. Use the slice for reads and writes while the borrow is active.
The offset and length can be expressions. Both are evaluated once on entry.
Guard a split with `if i > 0 && i < 256` before borrowing `buf[0,i]`
and `buf[i,256-i]`. Both slices must be nonempty and inside the buffer.
You can open another slice of the same buffer if their ranges are disjoint.
`slice shared header = buf[0,16] { print(header[0]); }` borrows read-only.
Live slices of the same parent can overlap only if both are shared.
After the last use, you can borrow the same range again inside the block.
`slice shared part = header[1,2] { emit(part[0]); }` uses offsets relative
to `header`. A shared parent allows only shared slices.

Keep assignments that determine slice selection or bounds unchanged under
`--baseline`, including indirect inputs through scalars and arrays.
In native C builds, `slice shared s = if flag { a[0,1] } else { b[1,1] } { emit(s[0]); }`
evaluates only the chosen range. If overlap depends on the choice, the
program checks the selected buffer and range on entry. Testing the same
unchanged scalar or literal `arg` position rules out the other owner in
each branch. Otherwise keep both owners available until the last use.
Reassign with `s = b[0,1];` inside the block after the last reachable
use of any derived slice. The new owner must be in scope when
`s` opens. `--verify` checks the selected ranges of fixed byte arrays
under each branch condition. It rejects slice reassignment and dynamic
allocation. Keep the condition and both ranges in the reviewed baseline.
For a failed range proof before the first loop, replay the reported
numeric inputs with an ordinary build.
If one arm borrows from a slice and the other
from its buffer, reading the result alone does not keep the slice live
on the buffer arm. To replay a range error, use the reported numeric
arguments. For a bad byte index, use the reported byte span to find the
access and compare `index` with `length`. The runtime lists `arg` calls evaluated in the selection and
bounds expressions of the affected slices and their parents. It also
tracks inputs through `let` bindings until reassignment.

You can write through the owner after
the last slice use, as in `slice shared h = buf[0,1] { emit(h[0]); buf[0] = 0; }`.
An exclusive slice also blocks owner reads until its last use. A store
through the slice keeps the borrow through its index and value. Count uses
through derived slices and on later loop iterations, including the condition.
Check each branch separately. `return;` ends the program, so later reads
outside that branch do not keep its borrow live. Parallel `files` blocks
forbid `return;`.
`--verify` checks dynamic ranges, overlap, index bounds and byte writes.
Runtime checks remain.

- With the Rust compiler and Z3, run `gilt contract-quality FILE --json`
  to check the contract independently of the body. `multiple` shows two
  replayed results. Check `no_result` for another input that allows none.
  `empty-domain` means no input qualifies. `no-result`
  shows an admitted input without a safe answer. `exactly-one` proves
  existence and uniqueness on a nonempty domain. Check the policy against
  independent examples and prove the body separately. Treat `incomplete`
  as unresolved.
  `result_domain: unrestricted` means every typed result is legal for
  every admitted input. `influence` distinguishes absent parameters
  from those proved irrelevant to admission and permitted results.
  Add `--strict` to fail on multiple results or absent or irrelevant
  parameters. Otherwise these findings are advisory.
- With the Rust compiler and Z3, run `gilt contract-compare OLD NEW
  --function NAME --json` on two source files. `compatible` preserves all
  old inputs and permits only old results on those inputs. `equivalent`
  also proves the reverse. Review any other outcome. Check protected
  dependencies, the implementation and callers separately. This command
  leaves exact baseline checks unchanged.
- For `.gilt`, run `gilt prove FILE --baseline TRUSTED.json --json` with
  Z3. Without a trusted baseline, omit `--baseline` and report that the
  proof covers only the current contracts.
- To protect helpers called by contracts, run `gilt baseline FILE
  --pin-dependencies --out TRUSTED.json` with the Rust compiler on the
  reviewed revision. Keep the snapshot outside the candidate's control.
  `prove --baseline` checks the resolved definitions transitively. Changes
  to those bodies need review, even if the contract text stays the same.
- With the Rust compiler, use `gilt obligation FILE --function NAME
  --baseline TRUSTED.json --out bundle.json` for a call-free function with
  only Boolean types and expressions. Replace `--out` with `--check` to
  match the inline admission and violation queries against the same source,
  reviewed baseline and compiler bytes. `matched` still trusts the SMT
  translator. It establishes no proof or certificate replay.
- For offline Boolean replay, use `--generate proof.json` in place of
  `--out bundle.json`, then `--replay proof.json --json` with the same
  inputs and compiler. Require `certificate_replay: "passed"`. The
  checker evaluates every Boolean case against the reconstructed violation
  query and checks one admitted input in the source interpreter. It trusts
  the inline translation. Both commands work without Z3 and accept at most
  12 parameters. Read `limits` for the query and certificate byte budgets.
- The standalone compiler can replay the `boolean-split-v1`
  output of `--generate` with `sha256sum` on PATH. Set
  `GILT_REPLAY_PRODUCER_SHA256` to the independently reviewed digest of
  the generating compiler. The checker matches both queries to the source
  translation, accepts any witness that satisfies the source preconditions
  and admission query, and checks the violation query at every split leaf. A replay
  leaves `proof`, `execution` and `translation_validation` at `not_run`.
- For a single call-free Boolean function, add `--require-replay proof.json`
  to `gilt build`. The Rust compiler still requires Z3 and reruns the
  checker on proof cache hits. `--replay-timeout-ms` accepts 0 through
  60000 and defaults to 10000. Check `source_proof.status` and
  `certificate_replay` separately. Without `--require-replay`, the build
  and each artifact report `certificate_replay: "not-run"`. Replay does
  not check the executable.
  An invalid replay budget or missing solver exits with status 2. Read
  `error` and the `not-run` verdicts from stdout before looking for artifacts.
- Add `--modular` to `gilt prove` to check callers against callee contracts.
  The verifier can reuse unchanged queries within one session. If a callee
  fails, `dependency-unverified` points to each blocked caller's body.
  Fix the callee first, then repeat the proof.
  On an installed standalone stage, `prove FILE --modular --recheck EDITED`
  checks exactly two revisions against the same optional baseline. The query cache
  lasts for that command. The stage replays concrete failures before reporting
  inputs. Tagged inputs use the native tag and payload, such as `1 255` for
  `Some(255)`. For `contract-insufficient`, check which guarantee the caller needs.
  An incomplete proof gives no confirmed input and blocks callers. Check the
  message for `unknown`, a timeout, a missing or failed solver, a malformed
  reply or a replay failure.
- `gilt test FILE --json` enumerates at most 65,536 inputs per function
  and runs examples. Use `gilt prove` for larger domains. `gilt samples`
  runs examples alone. A passing safety check can still lack a functional
  guarantee. Check that the postconditions describe the requested behavior.
  Derive boundary examples independently of the implementation. For a sequence
  on a ring, test both directions at exactly half a cycle. A proof can pass
  when the implementation and its contract share the same off-by-one error.
- For native validation, `gilt native-check FILE --out NEW_DIRECTORY`
  compares GCC output with the interpreter for supported finite inputs.
- With the Cargo compiler, `gilt --cli-version 2 build --target web --out app`
  builds each project source against its entry in the project contracts.
  For one file, pass its path and `--baseline FILE`. Use `--json` or
  `--jsonl` to match each artifact's SHA-256, target and entry points to
  its source. Check `source-proof`, `certificate-replay` and
  `executable-validation` separately. A skipped check supplies no evidence.
- Run `gilt build --list-targets` to check output kinds, backends and
  missing tools. Check Z3 separately on the verification line. Both
  compilers default to `--target native --emit exe` for the host.
  Production builds combine host aliases and check an explicit backend
  for each target. Use `linux-x86_64` as an alias for `native` on Linux
  x86-64. On Linux ARM64, `--emit object` and `--emit sharedlib`
  select the ARM64 backend by default.
  `--target web` and `--target wasm` default to `--emit module`.
  With the production compiler, repeat `--target` to select several
  targets. Its `--target all` includes
  every supported target for the requested output kind, even when a tool
  is missing. Omit `--emit` to mix executables and modules. The build
  publishes the directory only after every selected target succeeds.
  Standalone builds require a new directory. Check `build --list-targets`
  for missing host utilities. For standalone single-file builds, repeat
  `--target` to combine `native`, `web` and `wasm`. Standalone `--target all`
  selects only these three. With `--emit exe`, `--emit object`, `--emit staticlib`
  or `--emit sharedlib`, it selects only `native`. For a macOS
  cross-build, select one explicit macOS target and install Clang and
  `ld64.lld`. The standalone driver skips startup on the build host.
  Select Linux ARM64 and Windows targets individually on the standalone compiler.
- The standalone compiler also cross-builds `--target linux-arm64`. Use
  one unary `u8` arithmetic function without `requires` for an executable.
  For `--emit object`, return the `bool`, `u8` or `u64` argument or a literal
  of the same type. For `u64`, omit `requires` or use `requires x > 0;`.
  Use `--emit sharedlib` for multiple such functions. Check the executable
  and library consumers on a Linux ARM64 host.
- The production compiler writes executables directly with `--target linux-arm64`,
  `--target macos-arm64` or `--target macos-x86_64`. The macOS executable
  has an ad hoc signature. Check it with `codesign --verify --strict program`
  on macOS. Use one `u8` to `u8` function with
  byte literals, the argument and arithmetic only. Omit `requires`.
  The build records `execution: not-run`. Record whether you ran `program`
  natively, under emulation or under Rosetta. Record Rosetta as `translated`.
- Use `--target windows-x86_64` or `--target windows-arm64` for one
  `u8 -> u8` or `u64 -> u64` function without `requires`. Return the
  argument or a literal. Run `program.exe` on Windows with `0 VALUE`
  on standard input. A cross-build leaves execution marked `not-run`.
- For an Apple silicon dylib, use `--target macos-arm64 --emit sharedlib`
  with Clang 15 or newer and `ld64.lld`. The standalone driver accepts
  `requires x;` on a Boolean input or `requires x > N;` on a byte input
  with a literal `N` below 255.
  LLVM supports one `bool -> bool` or `u8 -> u8` identity or constant function.
  Include `program.h`, load `libprogram.dylib` and check that
  `gilt_abi_version()` returns 1 before calling `gilt_v1_NAME`.
- For a Windows x64 DLL, use `--target windows-x86_64 --emit sharedlib`
  with Clang 15 or newer and `lld-link`. The LLVM
  backend accepts one `bool -> bool` or `u8 -> u8` function that returns
  its argument or a literal. Include `program.h`, link `program.lib` and
  put `program.dll` beside the client. Check `gilt_abi_version() == 1`
  and read the output only when the call returns `GILT_V1_OK`. The standalone
  compiler supports `requires x;` on Boolean inputs and `requires x > N;`
  on bytes for a literal `N` below 255. You can also omit `requires`.
- The production compiler defaults to `--backend c` for native builds.
  Use `--backend llvm` with Clang 15 or newer for scalar `bool` and
  signed or unsigned 8, 16, 32 and 64-bit integer functions without
  `requires` or `decreases`. Bodies support calls, `if`, comparisons,
  `!`, short-circuit `&&` and `||`, checked arithmetic and `convert<T>`.
  The executable accepts decimal arguments in the declared range and
  prints signed results with a minus sign when negative. It exits with
  status 4 for invalid input and 3 for a failed runtime check.
  The build stops if Clang is missing. Compare both builds against the
  same baseline and independent expected outputs before timing them.
- On Linux x86-64, use `--backend direct` for nonrecursive scalar functions
  with signed or unsigned 8, 16, 32 and 64-bit integers and `bool`.
  Combine nested calls with `convert<T>`, checked arithmetic, comparisons,
  `if`, `!`, `&&` and `||`. Use simple comparisons in `requires`.
  In scalar programs with only `bool`, `u8` and `u64` and no conversions,
  mix `u8` and `u64` only in a single function without `requires`.
  Pass decimal values in the declared range. Only signed inputs accept
  a minus sign. A malformed or incomplete call exits with status 4.
  Arithmetic and conversion failures exit with status 3.
  Entry numbers start at zero in declaration order. The build
  needs Z3 and writes an ELF executable without native build tools.
  A single scalar function without `requires` or conversions can make a
  tail call with `decreases`. Use an unsigned measure. Other parameters
  and the result can be signed. Each step evaluates all arguments before
  replacing any parameter and reuses the same stack space.
  Functions can also take and return `Option` and `Result` with `bool`,
  signed or unsigned integer payloads of any supported width.
  Nested `match` arms can use outer bindings.
  Pass each tagged value as `tag payload`. Use `0 0` for `None`, tag 1
  for `Some`, tag 0 for `Ok` and tag 1 for `Err`. Invalid tags and
  payloads outside the selected case's range cause exit status 4 before
  the call. For `Result<i8, u8>`, `0 -1` and `1 255` are valid.
  Tagged signatures, `u16`, `u32`, signed integers and conversions
  bypass the native function cache.
  For repeated scalar call builds, set `GILT_NATIVE_CACHE` to a trusted
  private directory and `GILT_PROFILE` to an existing profile directory.
  Check `native.functions_reused` and `native.functions_compiled` under
  `measurements.counters` in the profile. Builds rerun proof by default.
  On Linux and macOS, set `GILT_PROOF_CACHE` to an absolute directory
  you own and trust with mode 0700 to reuse successful solver answers.
  Check `proof.persistent_hits`. Unset both caches for a clean comparison.
  Set `GILT_NATIVE_CACHE_BYTES` to limit retained entries. The default is
  64 MiB. Check `native.cache_retained_bytes` after eviction.
  The standalone direct backend accepts up to 256 functions. Bodies, contracts
  and examples can call later functions. Entry indices follow declaration
  order, start at zero and skip tests. A standalone source baseline pins
  declaration order. JSON matches functions by name. Both protect parameter
  and contract clause order. Arguments and results can be `bool`, `u8`,
  `u64`, `Option<T>` or `Result<T,E>`. Each payload can use any of the
  three scalar types. Use `match` to read either type. Encode `None` as
  `0 0`, `Some(x)` as `1 x`, `Ok(x)` as `0 x` and `Err(e)` as `1 e`.
  The body can use nested calls,
  literals, checked arithmetic, comparisons, `!`, `if`, `&&`
  and `||`. Only evaluated branches can trap. With scalar arguments and
  results, use `decreases` on an unsigned parameter and one self-call as
  a whole branch of the outer `if`. Arguments can call nonrecursive helpers.
  The executable checks the decrease and updates all arguments together.
  It checks `requires` in source order using signed mathematical integers.
  Intermediate values can be negative or exceed `u64`. Arguments must fit
  the callee's parameter types. Function bodies still use checked arithmetic.
  Send the decimal index and arguments separated by whitespace. Clean EOF
  exits 0. Invalid or incomplete input and failed preconditions exit 4,
  with only earlier replies on stdout.
- Use `gilt validate-translation SOURCE OUT/program` on a direct Linux
  x86-64 executable with one `u8` argument and a `u8` or `bool` result.
  Use one function without calls or `requires`. The checker compares branches,
  checked arithmetic and traps for one decimal record per byte. Inspect
  `function`, `expression` and `input` on failure. Require `translation_validation`
  to be `passed` and match both digests to the build. Keep the JSON report
  separate from source proof and execution results. Check `translation_checker`,
  `translation_trust` and `translation_timeout_ms`. A null timeout means no
  wall-clock limit. For wide integers, check `translation_solver_executable`
  and `translation_solver_args` before trusting the solver's answer.
- After `gilt runtime SOURCE --backend direct --out OUT` on Linux x86-64,
  use `gilt validate-translation SOURCE OUT/program` for one `while` with
  one indexed assignment, one top-level `assert` and decimal `print`.
  Use `arg(1)`, literals, locals, indexing, `+`, `<` and `==`. The check
  covers only arguments 0 through 4, four iterations, eight scalar locals,
  one array of up to eight `u64` cells, 16 operand stack words, 21 stdout
  bytes and 512 decoded operations per input. It trusts fixed I/O helpers
  and full writes. An unchecked out-of-bounds store fails. A reachable
  limit overrun gives `incomplete`. Check `inputs_checked` and `bounds`.
- For a direct tagged return, match one `Option<u8>`, `Option<u64>`,
  `Result<u8, u64>` or `Result<u64, u8>` argument without `requires`.
  Return `None` or a constructor with a bound payload or unsigned literal.
  The checker covers all `u64` tag and payload pairs in `0 TAG PAYLOAD`
  followed by LF and EOF. Tag 0 means `None` or `Ok`, tag 1 means `Some`
  or `Err`. `None` requires zero. Bad tags and out-of-range payloads must
  exit 4 without output. Inspect `payload_max_by_tag` and replay a failing
  `input` as `0 TAG PAYLOAD`. This check trusts the fixed decimal routines.
- For 1 to 16 `u64` arguments and a `u64` or `bool` result, use comparisons,
  `!`, `if`, `&&`, `||` and checked `+`, `-`, `*`, `/` and `%`. Omit calls
  and arithmetic in `requires`. The checker trusts the fixed decimal runner
  and Z3. It checks admission separately and compares results, rejected
  inputs with exit 4 and arithmetic traps with exit 3 across all input tuples.
  Expect `translation_admission: sat` and `certificate_replay: not-run`.
  Allow up to 256 operations each for source and decoded code and 10 seconds
  for the whole check.
- For direct Linux x86-64 calls, use 2 to 16 acyclic functions, each with
  1 to 16 `u64` arguments and a `u64` or `bool` result. Put guards in the
  body and omit `requires`. Inspect `translation_entries` for each public
  index and query digest. Each entry has the same operation limits after
  expanding calls. Replay a mismatch with `entry` followed by `input` in
  argument order. Unknown call targets give `unsupported`.
- For a linked Linux x86-64 LLVM comparison such as `x < 42` in one
  `u8 -> bool` function without `requires`, use `--backend llvm` with
  `--require-translation-validation`. Check the unoptimized image with
  `clang -O0 OUT/program.ll -o debug` and `gilt validate-translation SOURCE debug`.
  The checker covers all 256 inputs for two fixed Clang 21.1.8 layouts.
  Inspect `entry_linkage` for `call` or `inline` and `translation_trust`
  for startup, decimal input and libc assumptions. Other layouts can
  return `unsupported`. Execution and certificate replay remain separate.
- On Linux x86-64, use `gilt build FILE --baseline TRUSTED.json --emit object
  --out NEW_DIRECTORY` with the production compiler for one `u8 -> u8` or
  `bool -> bool` function returning the argument or a literal of the same
  type. The function can declare `requires`.
  Link `program.o` and include `program.h`. The direct backend exports
  `int32_t gilt_v1_NAME(uint8_t, uint8_t *)` using System V AMD64.
  Pass a writable output byte. Use 0 and 1 for booleans. Success returns 0.
  A null pointer or invalid boolean returns 1. A failed precondition returns
  2. Errors leave the output unchanged.
  Use `--emit staticlib` for one or more such functions. Include `program.h`
  and link `libprogram.a` after the client objects.
  Use `--emit sharedlib` for `libprogram.so` and `program.h`. Check that
  `gilt_abi_version()` returns 1 before calling the `gilt_v1_` functions.
  All three Linux x86-64 outputs also accept functions that return their
  single `Option` or `Result` argument unchanged without `requires`. Pass
  `gilt_tagged_v1` by value and a writable `gilt_tagged_v1 *` for output.
  Set the tag to 0 for `None` or `Ok`, 1 for `Some` or `Err`. Zero all
  seven padding bytes. Set the `uint64_t` payload to zero for `None` and
  0 or 1 for `bool`. For the selected 8, 16, 32 or 64-bit integer type,
  sign-extend signed values and zero-extend unsigned values to 64 bits.
  Invalid values return 1 without a write.
- The standalone Linux x86-64 driver accepts `bool` and integer functions
  for LLVM executables and C shared libraries. Clang translates the checked
  C expressions to `program.ll` for LLVM executables. Its LLVM shared
  libraries accept the tagged functions below with `bool`, `u8` or `u64`
  payloads. Omit `requires` and `decreases` for LLVM.
- On Linux x86-64, the production compiler's `--backend llvm --emit sharedlib` uses the same tagged
  ABI with Clang 15 or newer. Return the single `Option` or `Result`
  argument unchanged or match it and return a constructor in each arm.
  Use the bound payload, a literal or `None`. Omit `requires` and `decreases`.
- Use `--target linux-arm64 --emit object` or `--emit sharedlib` with the
  production compiler for the same byte and boolean functions on Linux
  ARM64. Both use AAPCS64. They also accept `u64 -> u64` functions that
  return the argument or a literal, optionally with `requires x > 0;` for
  argument `x`. Use `uint64_t` for the input and output storage. Run the
  client on Linux ARM64 or under emulation before claiming execution.
- For total pure functions without `requires`, `--target wasm` emits
  `program.wasm` directly after proof. Exports take and return `i32` for
  booleans and integers through 32 bits, and `i64` for 64-bit integers.
  Before calling, check arity, `Number.isInteger` or `typeof x === "bigint"`
  respectively, and the declared range. Read signed results directly.
  Use `result >>> 0` for `u32` and `BigInt.asUintN(64, result)` for `u64`.
  For `f32` and `f64`, pass a JavaScript `Number`. Wasm rounds each
  operation at the declared precision. Compare signed zeros with `Object.is`
  and test NaNs with `Number.isNaN`.
- `gilt build FILE --baseline TRUSTED.json --target native --target web --out NEW_DIRECTORY`
  produces a native runner and a JavaScript module from the same source.
  Supply inputs that meet the native entry contract. The runner reads a
  decimal function index followed by whitespace-separated unsigned arguments.
  Malformed numbers, overflow and out-of-range arguments exit with code 4.
  Compare both artifacts
  with the interpreter on boundary cases. A faulty emitter can introduce
  the same mistake into JavaScript code and its runtime check.
- In `build.json`, compare `compiler_sha256` with the gilt executable and
  each `artifacts` entry's `sha256` with the file at its relative `path`.
  Each entry names the target, backend and ABI. A null `baseline_sha256`
  means the build used no reviewed baseline. By default, `execution` and
  `translation_validation` stay at `not-run` even when `source_proof` passes.
  When present, standalone `compiler_sha256` covers the stage component
  checksums. `startup: passed` records a native launch with empty input
  or a module load. Reject an artifact if its digest differs from the
  trusted report, even if it starts and returns the expected answers.
  Standalone builds with required validation accept only a matching
  `linux-x86-64-u8-v1` report. The default timeout is 10000 ms.
  `--translation-timeout-ms N` accepts 0 through 60000. Zero expires
  immediately. A missing checker or unsupported target blocks publication.
- Add `--require-translation-validation` to a production `build` with
  `--backend direct` to check the staged Linux x86-64 executable before
  publication. All artifacts must pass. `--translation-timeout-ms N` limits
  each check. Inspect `artifacts` in stdout on failure. Simulation leaves
  `execution` at `not-run`.
- `gilt audit FILE` gives advisory examples of behavior permitted by simple
  `u8` contracts. Review intent before suggesting any contract change.
- For `.vts`, run `scripts/gilt-web build FILE TRUSTED.json NEW_OUTPUT.mjs`
  from the checkout with a standalone stage.
  Run the application's integration tests against the new module. The
  source proof excludes JavaScript callers and asynchronous scheduling.

## Repair a failure

Read the exit status and diagnostic code. Human diagnostics show the
counterexample before the source excerpt and shorten long lines. Use
`--json` for the full diagnostic and the UTF-8 byte range in the
original gilt source. Web proof diagnostics can refer to generated
functions. Reproduce the counterexample, trace the failing expression and
add a regression test when possible. For example, `x + 1` can overflow at
`x = 255` for `u8`. Check the required boundary behavior before choosing a
fix. If a diagnostic includes `branch`, inspect both the guard and the
selected arm. Preserve the admitted inputs and guarantees.

Rerun the same check. Report the scope of the proof, executable tests and
any remaining unknowns. An `execution-limit` means the interpreter exhausted
its budget. A missing solver, timeout or inconclusive result
leaves the obligation open.
