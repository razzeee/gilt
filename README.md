# gilt

gilt is an experimental programming language for agent-written software.
You write a contract that says what a function must do. When you or an agent
change the code, gilt checks the new implementation against that contract.
If it finds a violation, it replays the failing input in the interpreter.

[Getting started](https://razzeee.github.io/gilt/start/) ·
[Language reference](docs/language.md) ·
[Agent guide](skills/gilt/SKILL.md) ·
[Benchmarks](https://razzeee.github.io/language-benchmarks/)

## License

You may redistribute and modify gilt under the [GNU General Public License,
version 3 only](LICENSE) (`GPL-3.0-only`). This grant covers all of gilt's
own code, including the bootstrap compiler and embedded runtime. There is
no runtime or linking exception. Third-party components retain their own terms.

Running gilt does not by itself put your input or output under the GPL.
Generated code and executables can include parts of gilt's runtime. Before
distributing them, check which parts they contain. If the combined work is
covered by the GPL, distribute it under GPLv3 and provide Corresponding
Source for the whole covered work when you distribute object code.

## Find a bug a test misses

Suppose orders of $50 or more qualify for free shipping. Save this as
`checkout.gilt`:

```gilt
fn free_shipping(total: u64) -> bool
    ensures result == (total >= 50);
{
    total > 50
}

test large_order {
    free_shipping(60)
}
```

With [gilt and Z3 installed](https://razzeee.github.io/gilt/start/#install-gilt),
run these commands in the directory containing the file:

```sh
gilt samples checkout.gilt
gilt prove checkout.gilt
```

The $60 example passes. The proof fails with `counterexample: {"total":50}`.
Change `total > 50` in the body to `total >= 50` and rerun `gilt prove`.
The repaired function satisfies the promise for every `u64` input.

The proof depends on the promise you wrote. If someone changes both comparisons
to `>`, the proof passes and the store still charges shipping on a $50 order.
Keep the reviewed contract and independent boundary tests outside the change.

## Work in a project

```sh
gilt init shop
cd shop
gilt verify
```

This creates and verifies a starter project. Its `gilt.json` identifies the
sources, reviewed contracts, independent examples and benchmarks.
Use `.gilt` for every source file. If project discovery finds a `.proof`
file, gilt stops before reporting results for any source. Rename the file
to `.gilt` and update any explicit source paths in `gilt.json`.

| Project command | What it checks or produces |
| --- | --- |
| `gilt check` | Types, without a proof |
| `gilt test` | Examples in the project sources |
| `gilt verify` | Formatting, types, lint, source and independent examples, and proofs against the contract baseline |
| `gilt fmt --diff` | Formatting changes without writing files |
| `gilt lint --deny-warnings` | Contract warnings that fail the command |
| `gilt bench` | Timings for named workloads on the interpreter, native code or Wasm |
| `gilt doc` | Module and function documentation |

**Passing a file changes the scope.** `gilt check FILE` and `gilt test FILE`
enumerate up to 65,536 inputs per function. Larger domains require `gilt prove`.
Use `gilt check FILE --edition 1` for the project type checker.

In CI, pass a reviewed Git commit to `gilt verify --trusted-ref REF` to pin
the manifest, contracts and trusted examples. Choose that commit independently
of the proposed change. An unresolved proof, including a solver timeout,
blocks verification.

Run `gilt skills` for the bundled agent guide and `gilt help --json` for
project options. Project commands support `--json` and `--jsonl`.
See [project commands and exit codes](https://razzeee.github.io/gilt/commands/).

## Build for native and browser applications

Pure functions support `bool`, `u8`, `u64`, `Option<T>` and `Result<T, E>`.
Use exhaustive `match` to handle missing values and errors. See
[runnable examples](examples/unions.gilt) and [calling conventions](docs/union-types.md).
Use `.gilt` for source files.

From the repository root, build the [transfer policy](examples/transfer.gilt)
with Z3 and GCC. Use a new output directory. The last command requires Node.

```sh
gilt build examples/transfer.gilt \
  --baseline examples/transfer.contracts.json --target native --target web --out dual
printf '1 10 0 3 1\n' | ./dual/program
node --input-type=module -e "import {debit} from './dual/program.mjs'; console.log(debit(10n,0n,3n,true))"
```

Both calls debit three from ten. The native runner prints `7` and JavaScript
prints `7n`. The native runner reads a zero-based function index followed by
decimal arguments. See `dual/build.json` for function order and the source
proof. Native callers must satisfy the function's preconditions.

- Use `--target native` for the runner and `--target web` for the JavaScript
  module. Combine the flags to build both. The [browser bindings](skills/gilt/SKILL.md#browser-views)
  let a policy update DOM properties. The separate `.vts` frontend supports
  [immutable records](docs/browser-state-transitions.md).
- `--target wasm` emits WebAssembly directly for pure gilt functions without
  preconditions. It does not accept `.vts` files.
- A source proof cannot certify the generated executable. For small domains,
  [native validation](docs/native-validation.md) compares compiled output with
  the interpreter on every admitted input.

## Run a native program

Use a separate `program` file for mutable variables, arrays, byte slices,
loops and file processing. On Linux with GCC and Z3, try:

```sh
gilt runtime examples/array_fill.gilt --verify --out fill
./fill/program 256 255
```

The [example](examples/array_fill.gilt) prints `256`. The numeric verifier
checks arithmetic, bounds, assertions and termination using
[loop invariants and decreasing measures](skills/gilt/SKILL.md#prove-numeric-loops).
Runtime checks remain in the executable. Omitting `--verify` skips proof.
Add `--baseline reviewed.gilt` to `--verify` to pin assertions, loop
contracts and control flow during assignment repairs. File I/O, regex
search and JSON processing are outside the proof.

## Work on the compiler

Build from this checkout with stable Rust, Cargo and a C linker:

```sh
cargo build --locked --release --bins
export PATH="$PWD/target/release:$PATH"
```

Set `GILT_Z3` to the solver executable if `z3` is outside `PATH`.

### Build without Rust

On GNU/Linux with GCC and Z3, use the checked-in C seed to build the
[standalone compiler](docs/profiling.md#standalone-compiler):

```sh
bootstrap/gilt bootstrap first
first/gilt-driver rebuild second
second/gilt-driver prove examples/unions.gilt
```

`bootstrap/gilt` only builds the first stage. Keep each stage directory
together and use its `gilt-driver` for all commands. Run
`second/gilt-driver --help` to list them.

### Package the Linux compiler

On GNU/Linux, run `bash scripts/package-linux.sh dist` in a clean Git
checkout with Rust, Python 3.11 or later, binutils, GNU tar and gzip.
Install the matching `rust-docs` component before packaging or checking
notices. Both commands read `COPYRIGHT-library.html` from the toolchain.
Use a new directory for each build. The archive
contains the compiler, the standalone bootstrap sources, `LICENSE`,
dependency notices and a union example. To bootstrap offline, install a
POSIX shell, GCC with binutils and libc development files, GNU coreutils,
sed, cmp and Z3 before disconnecting. The unpacked archive needs neither
Rust nor Cargo.
For your own build, check the archive and extract it manually into a new
directory from the checkout root:

```sh
(cd dist && sha256sum -c *.sha256 && mkdir unpacked && tar -xzf *.tar.gz -C unpacked)
dist/unpacked/gilt-*/gilt --version
```

An adjacent checksum detects corruption. Anyone who replaces the archive
can also replace the checksum. To rehearse publisher verification on your
build, run `bash scripts/test-linux-provenance.sh dist/*.tar.gz` at the
revision you built. The script signs a copy of the manifest with a temporary
OpenSSH key in the `gilt-release` namespace. It deletes the keys and copies
on exit. The workflow produces no publisher signature for distribution.

Before extracting a signed download, obtain the full expected Git revision,
the publisher's public key and a trusted copy of `scripts/verify_linux.py`
independently of the download. Put `gilt` followed by a space and the
OpenSSH public key on one line in a separate `allowed_signers` file.
Keep the archive, its `.tar.gz.json` manifest and `.tar.gz.json.sig`
signature together. With Python 3.11 or later and OpenSSH `ssh-keygen`
with `-Y verify` support, run offline:

```sh
python3 scripts/verify_linux.py dist/*.tar.gz --allowed-signers ./allowed_signers \
  --revision "${EXPECTED_REVISION:?set the trusted Git revision}" \
  --host x86_64-unknown-linux-gnu
```

Stop on any error. Success means the key authorized for `gilt` signed
the manifest for the expected revision and compiler host, and the archive
matches its SHA-256 digest. Independent rebuilds check the build claim.

To install a signed download, keep a trusted copy of `scripts/linux_manifest.py`
beside the verifier from the same revision. Choose an existing directory you
own, with no symlinks in its path and no group or other write access. For
example, create a private prefix once and install without `sudo`:

```sh
prefix="$HOME/gilt versions"
mkdir -m 700 "$prefix"
python3 scripts/verify_linux.py dist/*.tar.gz --allowed-signers ./allowed_signers \
  --revision "${EXPECTED_REVISION:?set the trusted Git revision}" \
  --host x86_64-unknown-linux-gnu --prefix "$prefix"
```

The installer repeats verification, checks the local host, glibc and free
space, then checks the archive against the signed inventory and permitted
paths. Allow space for a private copy of the archive and its unpacked files.
It runs the staged compiler with `--version` before moving the directory
into place. This step requires `renameat2` with no replacement support.
An existing version directory stops the install. Run the compiler at the
path the installer prints.
The installer leaves `PATH` and shell configuration unchanged.

To try the standalone compiler alongside that version, see
[Try the standalone Linux compiler](docs/development.md#try-the-standalone-linux-compiler).
The `--trial` install builds a separate `stage/gilt-driver`. Keep using
the previous compiler's path for ordinary work.

Keep each archive, signed manifest and trusted revision. Install each version
in the same prefix with the command above. To select one, repeat its command
with `--activate`:

```sh
python3 scripts/verify_linux.py "${ARCHIVE:?set one archive path}" \
  --allowed-signers ./allowed_signers --revision "${EXPECTED_REVISION:?}" \
  --host x86_64-unknown-linux-gnu --prefix "$prefix" --activate
"$prefix/gilt" --version
```

The verifier locks the prefix, checks the installed files against the signed
inventory and runs the bundled sample in a private directory. On success it
atomically switches `"$prefix/gilt"` to the selected launcher. The sample
checks one example. It does not prove the program. If you set `GILT_NATIVE_CACHE`
or `GILT_PROOF_CACHE` to an existing trusted private directory, the launcher
uses a subdirectory named for the archive digest. Calling a version's binary
directly bypasses the launcher.

To roll back, activate the previous archive with its own revision. To remove
an inactive version, use its archive and revision with `--remove` in place of
`--activate`. Removal refuses changed or extra files and leaves caches intact.

For the [offline package check](docs/development.md#check-an-installed-linux-compiler-offline),
copy `scripts/check_linux_offline.py` to the host before disconnecting.
The guide lists prerequisites for each operation.

The [manual workflow](.github/workflows/package.yml) compares two clean
builds on one runner. A different user builds a third archive on a fresh
runner. Leave both inputs blank to compare archive and manifest SHA-256
digests across runners without uploading files. Each runner reports both
digests in its job summary.

With `review` set, each runner checks both digests and the archived notices
before upload. If either digest differs on the independent runner, supply a
separate human decision in `rebuild_review` to compare the reviewed files.
A mismatch blocks `gilt-linux`. The comparison job reports the first differing
entry when possible. After a match it checks the first build against `review`
again before uploading `gilt-linux`.

Only a successful comparison qualifies the `gilt-linux` workflow
artifact for that revision, toolchain and archive digest. The intermediate
build artifacts alone establish no agreement. To compare two downloaded
builds with their adjacent `.tar.gz.json` manifests, run:

```sh
python3 scripts/compare_linux.py first/*.tar.gz rebuilt/*.tar.gz
```

The command requires identical unsigned archives and manifests. It reports
the first differing tar entry or a difference in the archive encoding.
Append `--attestations first.statement rebuilt.statement` to report external
statement differences separately. This byte comparison does not authenticate
the publisher.

The manifest records the compiler host, Rust and Cargo versions,
Git revision, `Cargo.lock` digest, runtime libraries and
the minimum glibc version required by the binary's symbols. Install Z3
separately for `gilt prove`.

For your own build, check the manifest in the original checkout with the
same toolchain before bootstrapping. The check rejects extra entries,
including the `first` directory that the bootstrap command creates.

```sh
python3 scripts/linux_manifest.py check dist/*.tar.gz dist/unpacked/gilt-*/
```

Both manifest creation and verification reject files outside the package
inventory and scan file contents for build paths, including the checkout,
home and temporary directories. The check compares the archive and each
extracted entry with the manifest and runs
`gilt --version`. Only use it with trusted builds. The manifest and checksum
do not authenticate the publisher.

Run `python3 scripts/audit_evidence.py` separately in the checkout to list
missing `evidence/` references in Markdown by file and line. Private trials
may be absent. These reports do not block packaging. The audit compares
SHA-256 digests of the evidence files before and after the scan and fails
if any file changed, appeared or disappeared.

Before distribution, review `licenses.txt` in the archive. The packager reads
project notices from regular files committed at `HEAD`. This JSON file
lists the project tools and sources, Cargo dependencies by version and
license, and their notice texts. `linked` covers normal dependencies for
the host. `build_only` includes build dependencies and procedural macros.
Check the Rust runtime terms in `COPYRIGHT-library.html` separately.
The manifest's system libraries and command prerequisites are external.

The packager and notice checker require `GPL-3.0-only` in `Cargo.toml`
and an exact copy of [GNU's GPLv3 text](https://www.gnu.org/licenses/gpl-3.0.txt)
in `LICENSE`. The archive contains the same text in `licenses.txt`.

Distribution remains blocked pending human review. The bootstrap sources
alone do not provide Corresponding Source for the packaged Rust compiler.
[Stage the matching Linux source and compare the offline rebuild](docs/linux-source.md)
before review.
For a download under GPLv3 section 6(d), offer equivalent access to the
matching source at no extra charge and give clear directions beside the
binary. Include the preferred sources for modification, covered dependencies,
interface definitions and scripts needed to build, install and run the work.
Check any System Library exclusions and whether a User Product requires
Installation Information.

A human reviewer must verify source availability for the exact build,
license compatibility, copyright and attribution notices, and any required
change notices. Resolve all outstanding obligations before approval.
Keep their decision in a separate JSON file with `reviewer`, `decision`,
`archive_sha256`, `manifest_sha256`, `project_license` and an `unresolved`
list. Keep the `.tar.gz.json` manifest beside the archive. Run this in the
original checkout with the same toolchain:

```sh
python3 scripts/linux_notices.py check dist/*.tar.gz review.json
```

The check requires `approved`, the exact SHA-256 digests of the archive and
manifest, the declared license expression and an empty list of unresolved
obligations. The manifest must record the same archive digest. The check
rejects duplicate JSON keys and nonstandard numbers in either document.
It compares the archived notices with local sources. It cannot authenticate
the reviewer or decide whether the grants suffice. Supply the trusted record
as the workflow's `review` input to upload the matching candidate, checksum
and manifest. Public release requires separate authorization.

Run the example with the packaged compiler, then bootstrap a compiler
and use it to prove the example:

```sh
cd dist/unpacked/gilt-*/
./gilt --version
./gilt samples unions.gilt
bootstrap/gilt bootstrap first
first/gilt-driver prove unions.gilt
```

### Editor and contributor tools

Start `gilt lsp` over standard input and output for `.gilt`
files. It provides diagnostics, formatting, hover, symbols, function
completion, navigation and rename. [Try a repair in Neovim](https://razzeee.github.io/gilt/commands/#verify-an-edit-in-neovim)
to check an unsaved body against its project contract. Build with
`--features editor` for incremental [Tree-sitter recovery](vendor/tree-sitter-gilt/README.md).
For multi-file type checking, see the [workspace protocol](skills/gilt/SKILL.md#incremental-type-checks).

- [Contributor checks](AGENTS.md) and [CI workflow](.github/workflows/ci.yml)
- [Modular proofs](docs/modular-verification.md) and [verified changes](docs/verified-changes.md)
- [Compiler profiling and bootstrapping](docs/profiling.md)
- [Roadmap](ROADMAP.md)
- [Research results and next experiments](docs/paper-priorities.md)
- [Split benchmark suite](https://github.com/razzeee/language-benchmarks)
