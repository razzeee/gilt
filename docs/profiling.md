# Compiler profiling and bootstrapping

The [Blood compiler profiler](https://github.com/anomalyco/blood/blob/v0.0.21/compiler/drive_core/measure/profile.blood)
records stage times and cache activity. Its [bootstrap driver](https://github.com/anomalyco/blood/blob/v0.0.21/apps/bdev/main/bootstrap.blood)
measures compiler generations separately. We use the same distinction between
the cost of building an application and the cost of rebuilding its compiler.

## Compiler architecture

| Change | Production compiler | Standalone compiler |
| --- | --- | --- |
| Tokens and source spans | [Parser](../src/syntax.rs) consumes the generated scanner. | [Scanner](../bootstrap/scan.gilt) emits byte ranges and events. Follow the [regeneration checks](#bootstrap-checks). |
| Pure expressions | [Engine](../src/engine.rs) validates types and interprets examples and finite domains. | [Pure compiler](../bootstrap/pure.gilt) parses and checks expressions for each output mode. |
| Contracts and proofs | [Baselines](../src/baseline.rs) protect signatures and contracts. [Symbolic verification](../src/symbolic.rs) generates queries and replays counterexamples. | [Driver](../bootstrap/driver.gilt) compares reviewed inputs and requires the expected solver answers. [SMT definitions](../bootstrap/scalar.smt2) encode safety and admission. |
| Application builds | [Build command](../src/build.rs) proves the source before emitting [C](../src/native.rs), [JavaScript](../src/web.rs) or [Wasm bytes](../src/wasm.rs). | The pure compiler emits C for GCC or Clang and `wasm-ld`. Both compilers use the [ELF emitter](../bootstrap/elf.gilt) for `--backend direct`. Node runs JavaScript examples. |
| Imperative programs | [Runtime compiler](../src/runtime.rs) emits C. [Numeric verification](../src/runtime/proof.rs) is optional. | The [imperative compiler](../bootstrap/compiler.gilt) translates its own source and compiler tools to C. [Runtime lowering](../bootstrap/lower.gilt) generates optional Z3 proofs and keeps loop checks on both native backends. |

For an edit that changes caller behavior, check [workspace invalidation](../src/workspace.rs)
and [proof previews](../src/preview.rs) separately. Reusing a caller's type
check does not establish that its proof still holds.

For a backend change, start with the [native oracle](../tests/native.rs)
and [cross-compiler tests](../scripts/test_self_host.py). The shared corpus
compares formatting, contracts, proof outcomes and executable results.
Forward calls and comment formatting are deliberate differences tested
separately. See [standalone limits](#standalone-compiler) for the caller's
precondition obligations and the [development setup](development.md) to
run the comparison. A source proof and a reproducible bootstrap each leave
the behavior of the emitted program to be checked independently.

## Profile a command

Build both tools once. Set `GILT_Z3` to the solver executable if `z3` is
outside `PATH`.

```sh
CARGO_PROFILE_DEV_DEBUG=0 cargo build --locked --bins -j1
mkdir -p target/profiles
GILT_PROFILE=target/profiles target/debug/gilt prove bootstrap/lexer.gilt
GILT_PROFILE=target/profiles target/debug/gilt-web build \
  examples/browser-search/transitions.vts \
  examples/browser-search/transitions.contracts.json target/search.mjs
```

Use a fresh output filename for each web build. Both tools write a unique
JSON file in the existing profile directory on normal return, including
rejections. A profile write error warns on stderr and preserves the command's
exit status. Unset `GILT_PROFILE` to disable collection. Profiles include
function names. Delete old files when you no longer need them.

Schema 1 reports elapsed nanoseconds before profile serialization. Linux
`self_peak_rss_kib` covers the tool process alone and is null when unavailable.
`measurements.stages` and `measurements.functions` aggregate calls and elapsed
time by name on the command thread. Times include nested work. For example,
`proof.total` includes encoding and solving. Never sum all stages. Web records
produce several generated functions per source function.

`proof.solve` includes process creation, input, waiting and response handling
for uncached decisions. Two uncached inline checks for a function now share
a process. The solver drops the admission assumption before checking for
violations. `proof.solve.calls` counts batches and `proof.solver_queries`
counts individual queries. `proof.spawn` times the spawn call for every solver
process, including version and model requests. Z3 also initializes after
spawn. `proof.solver_queries` includes model requests and excludes version
checks. `proof.cache_insert_bytes` counts key and result lengths on insertion,
excluding allocator overhead. The verifier clears its in-memory cache at
4,096 entries before the next insertion. A new process starts empty.
Use `bench-workflow` to measure reuse within a session.

For production Linux x86-64 `--backend direct` builds, set
`GILT_NATIVE_CACHE` to an existing private directory you trust. The compiler caches
machine code for functions in the scalar call emitter, including branches
and checked byte arithmetic. Single functions with parameters and no
preconditions bypass this cache. `native.functions_reused`
and `native.functions_compiled` count functions in the cache-enabled path.
Changing a body, signature or contract invalidates the function and its
direct and indirect callers, including calls in contracts.
`native.direct_emit` includes cache access and ELF assembly. Source proof
runs before emission on every build. Unset `GILT_NATIVE_CACHE` to compare
against a clean build. Delete the directory when finished to reclaim space.

`GILT_NATIVE_CACHE_BYTES` limits the total size of stored entries across
compiler versions. It defaults to 64 MiB. Zero or an invalid value clears
entries in `native-v1` on the next cache-enabled build. Files in the
parent directory remain untouched. The compiler evicts the oldest
writes first. `native.cache_retained_bytes` reports the sum of entry file
lengths after eviction. A busy cache causes a clean build.

Each entry depends on the compiler executable digest, ELF emitter, target
ABI and code generation options. The next build discards unfinished writes
and recompiles missing or damaged entries. Checksums detect corruption.
Anyone who can write to the directory can supply executable code.

On Linux and macOS, `gilt build` can reuse successful solver answers
across processes. Set `GILT_PROOF_CACHE` to an absolute path to a trusted
directory you own with mode 0700. Keep it outside untrusted projects.
Anyone with write access can supply proof results. `proof-v1` stores a
digest for each reachable, verified pair of exact SMT queries. The key
includes the compiler and solver binaries, solver version and flags,
build selection, validation options and baseline. Baseline checks,
examples and requested translation validation still run.
`proof.persistent_hits` counts reused answers. `GILT_PROOF_CACHE_BYTES`
has the same limit rules as the machine code cache. Check
`proof.cache_retained_bytes` after eviction.

## Measure repeated edits

Run with Python 3, Z3, GCC and Node. The optional `--cgroup` flag requires
Linux cgroup v2 with `memory.peak` and a user systemd manager.

```sh
python3 scripts/edit_cycles.py --bin target/debug --cycles 100 \
  --cgroup target/cycles.jsonl
```

The script alternates the order of two conditions in the search implementation,
keeps its contracts fixed, builds JavaScript and runs the asynchronous adapter
checks under Node. The transfer proof and the exhaustive and native lexer
checks provide unchanged workloads. No cycle runs Cargo.

Each line records one completed cycle, including the raw compiler profiles.
Wall time includes starting the command and writing its profile. The script
prints medians and nearest-rank 95th percentiles. With `--cgroup`, each command
gets a fresh service. Timing excludes service startup. Peak charged bytes
include the Python measurement process, descendants and charged file cache.
Shared pages may be charged elsewhere. Compare runs with the same settings,
tool versions, build profile and machine load. Keep the first sample visible.

The script measures logical file sizes in a private temporary directory.
`artifact_bytes` includes native validation files and the published JavaScript.
`workspace_bytes` includes those files, inputs and the isolated XDG cache.
The script replaces outputs each cycle and retains the cache. The JSONL log,
compiler installation, system caches and transient disk peaks are outside
these counts. Cache size on disk cannot reveal retained memory in a long-lived
verifier.

## Paired query measurement

We ran 32 matched pairs with Z3 4.16.0 and prebuilt development binaries
without debug information or the editor feature. Each invocation started a
fresh process. We alternated the original transfer example with an edit
that added zero to the debit result. Both variants used the same trusted
baseline. We reversed tool order within each variant across runs. All proofs
passed and the standalone query hashes matched within every pair.

The original compiler reported a median of 168.7 ms and a 95th percentile of
217.3 ms. The revised compiler reported 79.6 ms and 94.5 ms. Other checks ran
on the same machine during part of the measurement. These figures compare
the two compiler builds on one workload. They include changes to the lexer
and diagnostics. They do not measure warm editor sessions.

## Bootstrap checks

The Python checks use the Rust compiler as stage zero. [The lexer rules](../bootstrap/lexer.gilt)
classify whitespace, digits and identifier bytes. The symbolic check proves
their source contracts. The [native test](../tests/bootstrap.rs) compiles
the rules through C and checks all 1,024 answers against Rust's byte predicates.
The generator combines these rules with the [two-byte scanner](../bootstrap/identifier.gilt).
It derives the identifier flags in the [byte table](../bootstrap/byte_classes.in)
from the scanner's results and checks that the flags reproduce all 65,536
lengths. The native test checks the lengths against Rust. Changing the second
byte rule to `identifier_start` breaks the source proof. The same change
in emitted C alone produces 530 mismatches.

The four-byte whitespace test expands each step as an `if` and requires
the scanner to stop at the end or at a non-whitespace byte. Three steps
fail on four spaces. Four steps pass the proof and all 80 combinations
of window length and space or letter patterns.

The [bootstrap compiler](../bootstrap/compiler.gilt) compiles its own
source, the [scanner](../bootstrap/scan.gilt), the [rule evaluator](../bootstrap/rules.gilt)
and the [table generator](../bootstrap/tables.gilt).
Its C target accepts integer variables, fixed arrays, expressions, branches,
loops, line input, arguments, assertions and output. It accepts up to 65,536
source bytes including line terminators, 32,760 tokens and 1,024 active
variables. The installed C route streams runtime source through a compactor
before this step. It discards comments and collapses whitespace outside
strings. The direct route reads token text into a growing line buffer
and keeps the original byte offsets. Its lowering stack grows with the expression.

The scanner target compiles the scanner loop into the Rust expression
included in the production parser. Each group of three numeric prints
reports a byte range and event: token, comment, missing BigInt suffix,
unterminated ASCII string or unexpected character. The Rust caller maps
events to source slices and diagnostics. The previous Rust scanner remains
an independent test oracle. The checked-in output lets Cargo build the first
compiler without a previous installation.

```sh
cargo test --locked --test bootstrap -- --include-ignored
cargo test --locked --lib scanner -- --include-ignored
python3 bootstrap/generate.py target/debug/gilt --check
python3 bootstrap/stages.py target/debug/gilt target/stages
```

Omit `--check` to regenerate after editing the sources. Rebuild and recheck.
The last command keeps the stages in a new directory. It reports elapsed
time including GCC, file sizes and the largest child peak RSS in KiB on Linux.
To repeat the next generation with the resulting compiler and GCC:

```sh
target/stages/stage2 bootstrap/compiler.gilt c > target/stages/stage3.c &&
gcc -std=c11 -O2 -s -DGILT_FILES -include src/runtime.c \
  target/stages/stage3.c -o target/stages/stage3
cmp target/stages/stage2.c target/stages/stage3.c
```

To rebuild both generations and all four scanner files without Rust, start
with a trusted stage executable and give the driver a new output directory:

```sh
python3 bootstrap/stages.py --from-stage target/stages/stage2 target/rebuild
```

The rule evaluator reads the scanner's byte ranges and checks functions with
one or two `u8` inputs, a `bool` or `u8` result and at least one `ensures`.
It supports comparisons, `&&`, `||`, conditionals and calls to earlier
one-argument functions. Once built, `rules` enumerates the inputs and checks
each postcondition without invoking GCC. A test changes a predicate at the
boundary and requires `rules` to report the failing expression's byte range
and input 128.

The standalone run compares the scanner and tables with the checked-in
files. `generate.py --check` also compares all 197,888 results with stage
zero and checks the table layouts against the grammar. Keep this independent
check when changing the bootstrap compiler. Matching generations alone
cannot detect a bug shared by both.

## Private standalone archive

On GNU/Linux x86-64, use a clean checkout with Python 3.11 or later,
Git, GCC, binutils, libc development files, GNU coreutils, sed, cmp and Z3.
Choose a new private directory outside the checkout:

```sh
python3 scripts/package_trial.py write "$HOME/gilt-trial"
python3 scripts/package_trial.py check "$HOME/gilt-trial"
```

`check` rebuilds from the current revision with the local toolchain. It
compares each file with that build, then checks the archive digest and
the entire `.tar.gz.json` manifest. Keep both files private. This check
does not authorize distribution or verify a publisher.

The GNU/Linux x86-64 trial supports glibc 2.44 or later. The manifest
records this minimum in `runtime.glibc_min` and `capabilities.host`.
`runtime.glibc_required` reports the highest glibc symbol version across
the packaged executables. Packaging fails if that version exceeds 2.44.
The manifest lists the libraries required by the launcher and its helpers. See
`capabilities` for kernel requirements and tools needed by each command.
Extract the checked archive in an empty directory. Keep the files together
and run `./gilt samples examples/transfer.gilt` inside the extracted
directory. The sibling `gilt-driver` supplies the launcher for rebuilds.

## Standalone compiler

On GNU/Linux, install GCC, GNU coreutils, sed, cmp and Z3. Run these
commands in the checkout with new output directories:

```sh
bootstrap/gilt bootstrap first
first/gilt-driver rebuild second
diff -qr first second
second/gilt-driver prove examples/unions.gilt
```

The checkout and Linux archive include `bootstrap/gilt` for
`bootstrap [STAGE] OUTPUT` only. Without `STAGE`, GCC compiles the
checked-in C seed. If you supply a previous `compiler` executable and it
fails, the bootstrap stops. Each stage installs `gilt-driver` and omits
the shell script, including the first stage.
The driver compares the generated C and scanner tables before publishing
the directory. Neither build needs Rust or Python. Equal output shows
that these stages reproduce themselves. Keep running the independent
checks above when you edit the compiler.

The [pure compiler](../bootstrap/pure.gilt) grows its token and expression
tables on demand. The C stage allocates pages of 512 words. The direct
stage doubles each mapping when an index exceeds its capacity. Token text
and decoded JSON use growing line buffers. Set `GILT_TOKEN_BYTES` to a
positive byte count to limit pure or direct runtime token text. Whitespace
and comments do not count. `GILT_ARITHMETIC_WORDS` limits the words used
for mathematical integers during example execution. The compiler links matching
delimiters and follows parent nodes when it emits an expression. Neither
operation needs a separate nesting limit.
Bodies, contracts and examples can call functions
declared later. Proofs follow dependency order. Entry indices and reviewed
source comparisons follow declaration order. It supports scalar
types, `Option`, `Result` and direct decreasing tail calls. `fmt` refuses
files with comments. `second/gilt-driver check` type-checks each source in the
nearest edition 1 project. Use `second/gilt-driver check examples/transfer.gilt
--edition 1` for one file. Run `second/gilt-driver test --list` in the project
to find test IDs, then pass an ID to `test --exact`. The installed stage
also checks separate `verify.examples` files during project tests.
With Z3, `second/gilt-driver verify --jsonl` checks formatting, types, lint,
examples and function proofs against the reviewed contract map. Require
project scope and a final summary with exit 0 for a full verification.
From a project root, `second/gilt-driver build --source src/main.gilt --out app`
verifies the entire project and compiles the selected program with GCC.
Use the exact project-relative source ID. Check the `source` and `scope`
rows in `app/build.json` under `verification.results`.
`project_inputs` lists the paths and SHA-256 digests of the manifest,
contract map, trusted examples and all selected sources.
Run `second/gilt-driver prove examples/transfer.gilt --modular` to prove callers
against callee contracts. Add `--recheck edited.gilt` for a second revision.
Only those two revisions share cached queries. Human output reports both
cache counts. `--json` reports the edited revision.

On Linux x86-64 with GNU time, run `python3 scripts/check_proof_cache.py second/gilt-driver`.
It checks the cold native build's source and baseline hashes, then compares
modular proof reports and failure witnesses with clean runs. Each recheck
includes the initial proof and the edit. The `clean` measurement covers the
edited file alone. Times are in nanoseconds. Peak RSS is the largest process
size in KiB reported by GNU time. The native build reports no hit count, so
its `cache_hits` is `null`.

`command_hits` records both revisions of each successful isolation check.
Repeating the same command must give zero hits on the first revision and
four on the identical second revision. After a successful pair, the script
changes the reviewed file, enables baseline checking or selects a missing
solver in a new command. Each change must fail on the first revision with
the same diagnostic as a standalone proof. These cases check isolation
between commands. Only source edits can exercise reuse within a command.

Run the named examples without Node, Z3 or a native toolchain:

```sh
second/gilt-driver samples examples/transfer.gilt
```

On GNU/Linux x86-64, compare the default and direct rebuild routes:

```sh
first/gilt-driver rebuild next
next/gilt-driver rebuild direct --backend direct
direct/gilt-driver samples examples/transfer.gilt
```

Both routes check the compiler seed and scanner tables and prove the
scanner rules with Z3 before publishing a new directory. The default C
route needs GCC and GNU sed. The direct route reuses the launcher.

The launcher in `303637f9` predates `rebuild`. To upgrade an installation
from that revision, use its `compiler` executable to build one intermediate
stage with the new launcher. The direct route needs this step too because
it copies the launcher. With the previous installation in `old`, run:

```sh
bootstrap/gilt bootstrap old/compiler bridge
bridge/gilt-driver rebuild next-c
bridge/gilt-driver rebuild next-direct --backend direct
```

To check both routes from the same previous compiler, run:

```sh
GILT_PREVIOUS_COMPILER="$PWD/old/compiler" \
  python3 -m unittest scripts.test_self_host.SelfHost.test_driver_previous_compiler \
    scripts.test_self_host.SelfHost.test_driver_rebuild
```

The first test passes the previous compiler to the installed `bootstrap`
command with the local compiler removed. The second
compares each stage's permissions with the intermediate stage
under a caller umask of `000`. It also checks the scanner tables and runs
the relocated second generation after removing its predecessors.

An installed stage can also start a C bootstrap with its bundled seed or
an explicit compiler. Both commands need GCC, GNU sed and Z3:

```sh
second/gilt-driver bootstrap from-seed
second/gilt-driver bootstrap old/compiler from-previous
```

`second/gilt-driver init demo` creates an
edition 1 project. `second/gilt-driver check demo --jsonl` checks its source
types. `second/gilt-driver test demo --exact src/main.gilt::seven` runs
one candidate example and the project's trusted examples.
`second/gilt-driver fmt examples/transfer.gilt --check` exits with
status 1 if the file needs formatting. Omit `--check` to rewrite it.
Run `second/gilt-driver build --list-targets` to check tool availability.
Native C builds use `CC` or GCC, an assembler and a linker. Web builds need Node. Wasm builds need
Clang, `wasm-ld` and Node. `--trusted-ref` needs Git.
Both rebuild routes compile
[driver.gilt](../bootstrap/driver.gilt) with the existing compiler operations.
The C bootstrap builds a [launcher](../bootstrap/driver.c) for process and
file access. Direct rebuilds copy that launcher and compile the gilt program
to ELF. Keep the stage
together when moving it. The launcher uses `/proc/self/exe` to find sibling
tools and `/proc/self/fd` for anonymous files.

Run `second/gilt-driver prove examples/transfer.gilt --baseline examples/transfer.contracts.json`
to check the reviewed contracts and prove the file with Z3. Set `GILT_Z3`
to the solver executable if `z3` is absent from `PATH`. The launcher needs
glibc 2.36 or later and a kernel that allows `pidfd_open` to enforce
timeouts for Z3 and the system `sha256sum`. Inline JSON proof reports hash the input
snapshots and the SMT batches sent to Z3.
For a modular proof, compare two copies against the same reviewed file:

```sh
cp examples/transfer.gilt edited.gilt
second/gilt-driver prove examples/transfer.gilt --modular \
  --baseline examples/transfer.contracts.json --recheck edited.gilt --json
```

`cache_hits` counts obligations whose solver input matched a successful
check in the first proof. The command runs examples again on the edit.
It discards the cache when it exits.

When upgrading an older installation, rebuild through C first so the direct
stage inherits the new launcher.

`samples` executes the seven tests and checks contracts on the calls they
make. A failed test reports its name and the byte range of its expression.
`second/gilt-driver check examples/transfer.gilt --json` reports `inconclusive`
for the transfer functions. Their `u64` parameters exceed the limit of
65,536 inputs per function. For `bool`, `u8`, `i8`, `u16`, `i16` and `Option<u8>` parameters within that
limit, `check` enumerates inputs before applying preconditions. It skips
named examples. `second/gilt-driver test examples/transfer.gilt --json` runs
the seven named examples too. Their success leaves the exhaustive result
inconclusive and the command exits with status 1.

With Node, Clang with Wasm multivalue support and `wasm-ld` installed:

```sh
second/gilt-driver build examples/recovery.gilt --baseline examples/recovery.contracts.json --target all --out app
```

`build` checks the reviewed contracts
and requires a complete Z3 proof before it emits `program`, `program.mjs`
and `program.wasm`. A reviewed source file also protects the example
expressions. The [standalone baseline checker](../bootstrap/baseline.gilt)
compares JSON signatures and contracts without Node. Use `baseline
SOURCE --out FILE.json` only for a new contract review.

The C entry point checks argument ranges but can return an answer outside
the proved domain. C callers must supply inputs that satisfy `requires`.
The direct executable checks supported preconditions in declaration order
and exits with status 4 on failure. JavaScript checks preconditions.
The standalone Wasm backend rejects functions with preconditions.
Source proofs do not verify the generated executables.
