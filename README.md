# gilt

gilt is an experimental programming language for agent-written software.
You write a contract that says what a function must do. When you or an agent
change the code, gilt checks the new implementation against that contract.
If it finds a violation, it replays the failing input in the interpreter.

[Getting started](https://razzeee.github.io/gilt/) ·
[Language reference](docs/language.md) ·
[Agent guide](skills/gilt/SKILL.md) ·
[Benchmarks](https://razzeee.github.io/language-benchmarks/)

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

With [gilt and Z3 installed](https://razzeee.github.io/gilt/#install-gilt),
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
Use `.gilt` for new files. Existing `.proof` files and baselines still work.

From the repository root, build the [transfer policy](examples/transfer.proof)
with Z3 and GCC. Use a new output directory. The last command requires Node.

```sh
gilt build examples/transfer.proof \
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
first/gilt rebuild second
second/gilt prove examples/unions.gilt
```

This compiler handles a subset of single-file programs. Use the Cargo
build for projects, editor support and verified imperative programs.

### Package the Linux compiler

On GNU/Linux, run `bash scripts/package-linux.sh dist` in a clean Git
checkout with Rust, Python 3.11 or later, binutils, GNU tar and gzip
installed. Use a new directory for each build. The archive
contains the compiler, the standalone bootstrap sources, dependency
licenses and a union example. To bootstrap offline, install a POSIX shell,
GCC with binutils and libc development files, GNU coreutils, sed, cmp and
Z3 before disconnecting. The unpacked archive needs neither Rust nor Cargo.
Check the archive and extract it from the checkout root:

```sh
(cd dist && sha256sum -c *.sha256 && tar -xzf *.tar.gz)
```

The [manual workflow](.github/workflows/package.yml) compares two clean
builds on one runner and a third build under a different user on a fresh
runner. Only a successful comparison qualifies the `gilt-linux` workflow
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

The manifest records the compiler host, Rust and
Cargo versions, Git revision, `Cargo.lock` digest, runtime libraries and
the minimum glibc version required by the binary's symbols. Install Z3
separately for `gilt prove`.

For your own build, check the manifest in the original checkout with the
same toolchain before bootstrapping. The check rejects extra entries,
including the `first` directory that the bootstrap command creates.

```sh
python3 scripts/linux_manifest.py check dist/*.tar.gz dist/gilt-*/
```

The check compares each extracted entry with the manifest and runs
`gilt --version`. Only use it with trusted builds. The manifest and checksum
do not authenticate the publisher.

Run the example with the packaged compiler, then bootstrap a compiler
and use it to prove the example:

```sh
cd dist/gilt-*/
./gilt --version
./gilt samples unions.gilt
bootstrap/gilt bootstrap first
first/gilt prove unions.gilt
```

### Editor and contributor tools

Start `gilt lsp` over standard input and output for `.gilt` and `.proof`
files. It provides diagnostics, formatting, hover, symbols, function
completion, navigation and rename. [Try a repair in Neovim](site/src/content/docs/commands.md#verify-an-edit-in-neovim)
to check an unsaved body against its project contract. Build with
`--features editor` for incremental [Tree-sitter recovery](vendor/tree-sitter-gilt/README.md).
For multi-file type checking, see the [workspace protocol](skills/gilt/SKILL.md#incremental-type-checks).

- [Contributor checks](AGENTS.md) and [CI workflow](.github/workflows/ci.yml)
- [Modular proofs](docs/modular-verification.md) and [verified changes](docs/verified-changes.md)
- [Compiler profiling and bootstrapping](docs/profiling.md)
- [Roadmap](ROADMAP.md)
- [Research results and next experiments](docs/paper-priorities.md)
- [Split benchmark suite](https://github.com/razzeee/language-benchmarks)
