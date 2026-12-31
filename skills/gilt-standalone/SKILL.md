---
name: gilt-standalone
description: Use when checking a .gilt edit, proving contracts or choosing a build target with the standalone gilt trial.
---

# Check a change with standalone gilt

Use the selected trial executable for `gilt` below. Keep its siblings together.
Run `gilt --version` to identify it and `gilt --help` for supported requests.
These commands and this guide need no solver or development tools.

For a project with package metadata, run `gilt package api --json` with Node.js.
Read public functions from `exports` and contract helpers from `definitions`.
Inspection checks types without proving the contracts.
Run `gilt docs` to write `.gilt/docs/index.html` or `gilt docs --open` to
open it with xdg-open. Use `gilt docs --json` for the public API and prose.
Add guides in `guides/*.md`. Repeat `--include PROJECT` for a shared HTML
preview. Copy the whole `.gilt/docs` directory to search offline.
Use `gilt docs --store DIR` to preview a new version with release history.
Read `exports[id].introduced` and `exports[id].history` with `--json`.
Check `removals` for exports dropped in this version. Guide links to
`index.html#main.discount` stay on the guide's release.
Check each export's proof status. Missing Z3 leaves proofs incomplete.
Use `package.examples` to map exports to exact same-file test IDs.
Leave one blank line after the `//!` overview and put `///` directly above
the function. In a test, indent `(discount(50) == 50)` by four spaces on
its own line. Use literal arguments and result. Check `exports[id].examples`
separately from the proof.
Run `gilt docs --check` to check public prose, selected examples and
internal links without writing a preview. Add `--json` for diagnostics.

Run `gilt package baseline --store DIR --json` with Node.js and Z3 to verify
the candidate against its own contract map and read the last release.
Use a trusted store outside the project. Only an explicit empty history
allows a first release at 1.0.0. The command writes no release.
Restore complete releases with their docs. gilt repeats verification on
the stored inputs and checks the recorded API and proof results.

Run `gilt package diff --store DIR --json` before editing the version.
Read `minimum_version` only on success. Exit 3 means the comparison or
verification is incomplete, even if a known change requires a major bump.
Inspect `witness.allowed_by` for the revision that permits a call or result.
An `allowed_result` can break a guarantee even if the body never returns it.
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

For one locked module and its direct caller, run
`gilt package consumer --store DIR --workspace modules.json --locked 1.0.0 --baseline trusted.gilt --json`.
Keep the reviewed caller contracts and tests in a separate trusted source.
Check `locked` and `proposed` for failures. A pass covers only this workspace.
An upgrade can fail when a called export disappears or changes type.
Read `package.bump` separately.

## Try a file offline

Save this as `keep.gilt` in an empty directory:

```gilt
fn keep(n: u8) -> u8
    ensures result == n;
{
    n
}

test upper_bound {
    keep(255) == 255
}
```

```sh
gilt samples keep.gilt
gilt check keep.gilt --json
```

The first command runs one example. The second checks the contract for
all 256 inputs. Change the body to `if n == 255 { 0 } else { n }` and
repeat both commands. Both should fail at 255.

## Export JavaScript and Wasm

Save `fn narrow(x:u16)->u8 {convert<u8>(x)}` as `narrow.gilt`.
Run `gilt runtime narrow.gilt --emit module --out modules` with Node.js,
Clang with Wasm multivalue support and `wasm-ld`. The command writes
`program.mjs`, `program.wasm` and `build.json` together. Both modules
return 255 for `narrow(255)` and reject `narrow(256)`. This mode checks
values at runtime. It accepts pure functions without contracts, generics
or recursion and provides no source proof.

## Call a native library

Save `program { extern wgpuGetVersion() u32; let v = wgpuGetVersion(); print(v); }`
as `probe.gilt`. Replace `ABSOLUTE_PATH` with the full path to `libwgpu_native.so`.
Run `gilt runtime probe.gilt --backend c --library ABSOLUTE_PATH --out probe`.
Run `probe/program` to print the version. Declare functions first. Match the
C header exactly. Only `uint32_t` results and `uint32_t` arguments are
supported. Pass literals or scalar variables. Assign each result to a
variable. External calls exclude `--verify` and the direct backend.

## Replay an application

With Node.js 22 or later, run `gilt init counter --app counter` in an
empty directory. Substitute `checklist` or `catalog` for the starter name
to try another application. Only the standalone compiler supports these
projects. Use `native` and `web` for applications. Wasm builds modules.

Run `gilt replay counter increment increment`. Each JSON line contains
the committed state and view. Expect counts of 0, 1 and 2. Replay checks
the selected actions. It does not prove a contract or open a window.

For a form, pass the field ID and its value together. Run
`gilt init catalog --app catalog` and
`gilt replay catalog query=Tokyo query=missing query=`.
Expect one book, no books and all books after the initial view.
For live results, set `service` in `results.json` to an object with `url`,
`maxBytes`, `maxRows` and `timeoutMs`. The endpoint must use HTTPS or
loopback HTTP. Keep the original `search.contracts.json` beside `search.gilt`.
Live replay and builds use Z3 and `sha256sum` to prove the ticket decisions
against the baseline pinned in the compiler. Replay skips the main proof.
With Node.js on the path, `gilt lsp` checks handlers in the open application entry.
Native live builds need libcurl 7.68 and JSON-GLib 1.10 development files.

Pass `compact_view` to toggle compact rows. Replay skips storage.
Reopen the desktop app or reload the page to check the saved switch.

Run `gilt build catalog --target server --out catalog-site` and
`node catalog-site/server.mjs 8000`. Open `http://127.0.0.1:8000/?q=Tokyo`
with scripts disabled. Search for `Paris` to see the next result in HTML.
With scripts enabled, the browser keeps the initial results and any edits
you made before startup. If page and script versions differ, use the GET form.

On Linux x86-64, install Node.js, Z3, GCC, pkg-config and the GTK 4
development files. Run `gilt build counter --target native --out desktop`.
Run `./desktop/program` with the GTK 4 runtime in a
Wayland or X11 session. Tab to Increment and press Space. The count becomes 1.

With Node.js and Z3, run `gilt build counter --target web --out site-out` with a new
output directory. Serve it with `python3 -m http.server --bind 127.0.0.1
--directory site-out`. Open `http://127.0.0.1:8000/`. Tab to Increment and
press Enter. Count should change from 0 to 1.

Run `gilt build counter --target native --target web --out pair`
to publish both after project verification. Run `./pair/native/program` and
serve `pair/web`. Read `pair/build.json` for the source proof and each
target's services and limits. Use a new directory. Add `--json` for the
receipt or diagnostics on stdout.

Run `gilt init checklist --app checklist` and use `checklist` in either
build command. Run `gilt replay checklist checks__tests_passed`.
Expect one completed check and a disabled Publish button. In the window
or browser, turn on all four switches, activate Publish and turn one
switch off. The Published message should disappear.

## Choose the evidence

Keep reviewed contracts and expected results separate from the edit.
Use `.gilt` for sources. Preserve comments when editing by hand.
The standalone formatter refuses files with comments.

- `gilt check FILE` enumerates up to 65,536 inputs before preconditions
  for bool, u8, i8, u16, i16, `Option<bool>` and `Option<u8>`. One optional byte has
  257 inputs: `None` and `Some(0)` through `Some(255)`.
  `Option<bool>` has three inputs: `None`, `Some(false)` and `Some(true)`.
  `Option` and `Result` accept Boolean, unsigned byte and signed byte payloads.
  `Result<bool,bool>` checks `Ok(false)`, `Ok(true)`, `Err(false)` and `Err(true)` in order.
  For records, multiply the field counts. For enums, add the payload
  counts and count each case without a payload once.
  `gilt test FILE` also runs examples.
- `gilt check FILE --json` runs the same exhaustive check as `gilt check FILE`.
  `gilt check FILE --jsonl` checks types only.
- `gilt --cli-version 2 check PATH` checks types only. Read the selected
  scope and source files. Examples, exhaustive checks, proof and baseline
  checks are skipped.
- `gilt --cli-version 2 prove PATH` proves contracts without running examples.
  `gilt exhaustive PATH` enumerates inputs without running examples. Exit 3
  means verification is incomplete. An unbounded string input produces
  `verification-limit` with zero admitted inputs.
- `gilt --cli-version 2 test PATH` runs source and independent examples.
  Use `--exact FILE::NAME` to select one example.
- `gilt --cli-version 2 build PATH --out DIR` uses project contracts.
  For a single file, supply `--baseline FILE`. Choose a new output directory.
- `gilt --cli-version 2 verify PATH --trusted-ref HEAD` checks exact contracts
  and pins their helpers. For a schema 2 snapshot, keep the definitions
  and bindings produced by `baseline --pin-dependencies` on the reviewed
  source. The driver checks them against the Git revision first.
  Add `--allow-compatible` to compare integer and
  Boolean contracts before proving the candidate. A function named `invariant`
  requires proofs of the initial states and admitted steps.
  Protected builds require exact contracts. Use `--out DIR` with
  `--require-replay FILE` or `--backend direct --require-translation-validation`.
- `gilt check FILE --edition 1` checks types only. For an edition 1
  project, `gilt test PATH` runs examples. Run `gilt verify` at the
  project root with Z3 and require whole-project scope.
- `gilt prove FILE --baseline TRUSTED.json` uses Z3 for source proof.
  Run `gilt baseline FILE --pin-dependencies --out TRUSTED.json` on
  reviewed code to pin the helpers called by contracts.
  For records and enums, keep the reviewed field order, case order and
  payload types. Use `--modular` to prove callers against their helpers'
  contracts. Both modes replay counterexamples and report the failing
  expression and input. For records and enums, `--modular --json` preserves
  nested fields and payloads. A contract that admits no inputs fails with
  `vacuous-contract`. A `dependency-unverified` diagnostic points to a
  blocked caller's body. Fix the helper first, then repeat the proof.
  Use a separate reviewed source to pin tests too.
  Put z3 on PATH or set GILT_Z3. Inline JSON and witness hashes need
  sha256sum. A timeout, unknown answer or inconclusive check leaves
  verification incomplete. Report the failing expression and input.
- `gilt build --list-targets` checks local tools. Verified builds need
  Z3 and sha256sum. Check generated code separately against independent
  expected results. A source proof covers the source contract only.
  Select one Linux ARM64, macOS or Windows target at a time. For a single
  file, repeat `--target` to combine `native`, `web` and `wasm`. These are
  the only targets in `all`. With `--emit exe`, `--emit object`,
  `--emit staticlib` or `--emit sharedlib`, `all` selects only `native`.
- With Clang and ld64.lld, build one unary u8 arithmetic function without
  requires for `--target macos-arm64` or `--target macos-x86_64`. For an
  Apple silicon dylib use `--target macos-arm64 --emit sharedlib --backend llvm`
  with one bool or u8 identity or literal. Omit `requires` or use `requires x;`
  for a Boolean or `requires x > N;` for a byte and a literal below 255.
  Run each artifact on its target Mac.
- Use `--target linux-arm64` alone for one unary `u8` arithmetic function
  without `requires`. For `--emit object`, return the `bool`, `u8` or `u64`
  argument or a literal of the same type. For `u64`, omit `requires` or use
  `requires x > 0;`. Use `--emit sharedlib` for multiple such functions.
  Check `gilt_abi_version() == 1` before calling `gilt_v1_*` on Linux ARM64.
- Cross-build one `u8` or `u64` identity or literal without `requires`
  with `--target windows-arm64` or `--target windows-x86_64`. Run
  `program.exe` on the matching Windows host with `0 VALUE` on stdin.
- For a Windows x64 DLL, use `--target windows-x86_64 --emit sharedlib`
  with Clang and `lld-link`. Export one `bool` or `u8` identity or literal.
  Omit `requires` or use `requires x;` for a Boolean or `requires x > N;`
  for a byte and a literal below 255. Link `program.lib` and place
  `program.dll` beside the client. Check `gilt_abi_version() == 1`.
- On Linux x86-64, use `--emit staticlib` for one or more functions
  that meet the direct object restrictions. Include `program.h` and
  link `libprogram.a` after the caller objects.
- Use `build --backend llvm` with `ld.bfd` and Clang 15 or newer for
  `bool` and integer functions. Omit `requires` and `decreases` for LLVM.
  With `--backend c --emit sharedlib`, call `gilt_c_v1_*` with `int64_t`
  for signed values and `uint64_t` otherwise. Pass the output pointer last.
  With `--backend llvm --emit sharedlib`, return one `Option` or `Result`
  unchanged or match it and return constructors with bound or literal
  payloads or `None`. Use `bool`, `u8` or `u64` payloads. Check ABI version
  1 before calling `gilt_v1_*`.
- Use `build --emit sharedlib` with `ld` for the direct object functions.
  Load `libprogram.so` and check `gilt_abi_version() == 1` before calling
  `gilt_v1_*`. For runtime checks alone, use `runtime --emit sharedlib`
  with the C backend. This exports `gilt_v2_*` with input and output buffers
  of 64-bit words. Check for version 2 and use the sizes in `program.h`.
