# Compiler profiling and bootstrapping

The [Blood compiler profiler](https://github.com/anomalyco/blood/blob/v0.0.21/compiler/drive_core/measure/profile.blood)
records stage times and cache activity. Its [bootstrap driver](https://github.com/anomalyco/blood/blob/v0.0.21/apps/bdev/main/bootstrap.blood)
measures compiler generations separately. We use the same distinction between
the cost of building an application and the cost of rebuilding its compiler.

## Profile a command

Build both tools once. Set `GILT_Z3` to the solver executable if `z3` is
outside `PATH`.

```sh
CARGO_PROFILE_DEV_DEBUG=0 cargo build --locked --bins -j1
mkdir -p target/profiles
GILT_PROFILE=target/profiles target/debug/gilt prove bootstrap/lexer.proof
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

The Rust compiler is stage zero. [The lexer rules](../bootstrap/lexer.proof)
classify whitespace, digits and identifier bytes. The symbolic check proves
their source contracts. The [native test](../tests/bootstrap.rs) compiles
the rules through C and checks all 1,024 answers against Rust's byte predicates.
The generator combines these rules with the [two-byte scanner](../bootstrap/identifier.proof).
It derives the identifier flags in the [byte table](../bootstrap/byte_classes.in)
from the scanner's results and checks that the flags reproduce all 65,536
lengths. The native test checks the lengths against Rust. Changing the second
byte rule to `identifier_start` breaks the source proof. The same change
in emitted C alone produces 530 mismatches.

The four-byte whitespace test expands each step as an `if` and requires
the scanner to stop at the end or at a non-whitespace byte. Three steps
fail on four spaces. Four steps pass the proof and all 80 combinations
of window length and space or letter patterns.

The checked-in table lets Rust build
stage zero without a previous compiler. The scanner loop still runs in Rust.

```sh
cargo test --locked --test bootstrap -- --include-ignored
python3 bootstrap/generate.py target/debug/gilt --check
```

Omit `--check` to regenerate the table after editing the predicates. Rebuild
and recheck before using it. The next step is a scanner that consumes a byte buffer and returns tokens
with source offsets. It needs bounded iteration and indexed storage. Compare
token streams and diagnostics on valid and malformed sources before switching
the production parser. A complete compiler also needs collections and an I/O
interface for source files, artifacts and solver processes.

Once gilt can express the compiler, use stage zero to compile it.
Have that compiler build the same sources again. Record time, peak memory,
artifact sizes and proof results for each generation. Compare deterministic
outputs and run the same acceptance, rejection and executable tests on each
generation. Agreement checks reproducibility. It cannot rule out a shared
compiler bug. The SMT translation, solver and backends remain trusted.
