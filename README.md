<img src="assets/icon.svg" width="64" height="64" alt="">

# gilt

gilt is a programming language for agent-written software. The compiler checks
that changes preserve the guarantees you declare. The name comes from the
German phrase "die Bedingung gilt", meaning "the condition holds".

[Catch a broken change](https://razzeee.github.io/gilt/) walks through
installation, a failing proof and the repair.

The commands are now `gilt` and `gilt-web`. Run `gilt skills` for the bundled
agent instructions. Existing `.proof` files and contract baselines still work.
`GILT_Z3` and `GILT_PROFILE` take precedence over `PROOF_Z3` and `PROOF_PROFILE`.
Earlier benchmark records use the names `proof-lang` and `proof-web`.

**Research status:** source proofs work; general application coverage and total
lifecycle-cost parity remain unproved. The [browser state slice](docs/browser-state-transitions.md)
compiles TypeScript-shaped immutable records and verified transitions to JavaScript
and runs them inside an asynchronous search UI. Rust/Verus integration is being investigated separately
in Aileron; it does not settle the browser-language direction.

A [prospective agent comparison](docs/browser-agent-value-followup-results.md) now
shows a bounded positive result: source-contract proofs with 8.3% more input and
2.3% more output tokens than strict TypeScript plus tests, with 8/8 successes in
each arm. This is supplied-contract state maintenance, not whole-project productivity
or total lifecycle-cost parity.

```sh
# Requires Cargo, Node and Z3 (set GILT_Z3 if needed).
python3 scripts/browser_search_demo.py
# Open target/browser-state/prototype.html; no server needed.
```

## Incremental type checking

`gilt workspace modules.json` keeps module signatures in memory. Send changed
file indices on stdin. The [workspace protocol](skills/gilt/SKILL.md#incremental-type-checks)
describes the manifest and responses. Run proof separately before accepting a change.

## Build the same source for native and web

`--target wasm` emits `program.wasm` directly for proved pure functions
without preconditions. Use `i32` arguments for booleans and bytes, and `i64`
for unsigned 64-bit values. The proof covers the source. The emitter has
separate differential tests. See [tagged unions](docs/union-types.md) for
the native, JavaScript and Wasm conventions for `Option` and `Result`.

Use `.gilt` for new scalar policies. With Z3 and GCC installed, build the
compiler once and run:

```sh
cargo build --locked --bins
target/debug/gilt build examples/transfer.proof \
  --baseline examples/transfer.contracts.json --target both --out target/dual
printf '1 10 0 3 1\n' | target/dual/program
node --input-type=module -e "import {debit} from './target/dual/program.mjs'; console.log(debit(10n,0n,3n,true))"
```

Both calls debit three from ten. Use a fresh output directory and choose
`native`, `web` or `both`. The compiler verifies the source once and writes
the proof report and native function order to `build.json`. The native runner
reads a zero-based function number and decimal arguments. Supply only trusted,
in-range arguments that meet the preconditions. JavaScript uses `bigint` and
`boolean`. The proof covers the source. Run [native validation](docs/native-validation.md)
separately for small domains and test the JavaScript integration.

The same build command accepts existing `.vts` files and their protected
baselines. JavaScript retains the record wrappers. Native callers access
individual scalar projections in the reported order. Record declarations
still require the `.vts` frontend. The `gilt-web` command remains available.

## Native programs with runtime checks

On Linux with GCC, `gilt runtime main.gilt --out app` builds a standalone
`app/program`. This experimental dialect supports mutable u64 values,
fixed arrays, loops, command arguments and line-oriented file I/O.
For example, this program prints the numbers 0 through 3:

```gilt
program {
    let i = 0;
    while i < 4 {
        print(i);
        i = i + 1;
    }
}
```

The executable checks bounds and arithmetic at runtime. Without `--verify`,
it can loop indefinitely. The default command produces no proof.
Verified functions and `program` blocks belong in separate files.
See the [runtime syntax](skills/gilt/SKILL.md#native-programs-with-runtime-checks).

### Prove array access and loop termination

```sh
target/debug/gilt runtime examples/array_fill.gilt --verify --out target/fill
target/fill/program 256 255
```

The [example](examples/array_fill.gilt) prints `256` for these inputs.
With Z3, `--verify` proves arithmetic safety, array bounds, assertions and
termination for all valid numeric arguments. Omit `--out` for proof alone.
Each loop needs [invariants and a decreasing measure](skills/gilt/SKILL.md#prove-numeric-loops).
An invariant can quantify over a range of indices. The compiler retains
the native runtime checks. A failed or inconclusive proof blocks the build.

The proof covers the current source. Runtime programs have no protected
baseline. Review changes to assertions separately. File processing, argument
parsing, output errors and the generated executable are outside the proof.

## Editing and reviewing contracts

`gilt audit FILE` checks whether changing a `>=` or `<=` guarantee to equality
still verifies and rules out a result the original contract permits. It reports
an example of that flexibility. Decide whether it was intentional. The audit
only covers call-free functions with one `u8` input, a `u8` output and simple
comparisons. It lists skipped functions, leaves baselines alone and never
establishes that a specification is complete.

For a failed postcondition on a top-level `if`, JSON diagnostics include
the evaluated guard, selected branch, byte ranges and result. The guard
itself can be wrong. `python3 scripts/branch_repair.py target/debug/gilt`
compares a fixed operator search with and without these ranges on three faults.

Build with `cargo build --locked --features editor` to enable incremental
Tree-sitter symbol recovery in `gilt lsp`. The [grammar and highlight queries](https://github.com/razzeee/tree-sitter-gilt)
cover pure `.gilt` and `.proof` files. The compiler includes the
[generated parser](vendor/tree-sitter-gilt/README.md) for offline builds.
Only the compiler parser can admit a file for verification.

## A concrete proof

The toolchain now proves a pure transfer policy over **all 2^193 combinations** of
three `u64` inputs and one authorization boolean. It establishes checked arithmetic,
balance conservation, unchanged balances on rejection, and exact transfers when
authorized and feasible. Z3 checks the symbolic obligations; this is not sampling.

The end-to-end demo also accepts a valid refactor, rejects authorization/arithmetic
regressions with interpreter-replayed counterexamples, and blocks specification
weakening against a supplied contract baseline.

```sh
python3 -m venv .venv
.venv/bin/python -m pip install -r tools/requirements.txt
export GILT_Z3="$PWD/.venv/bin/z3"
cargo build --locked

target/debug/gilt prove examples/transfer.proof \
  --baseline examples/transfer.contracts.json --json
python3 scripts/prove_demo.py --out target/transfer-demo
```

The demo output directory must be new. See [the execution plan](PLAN.md),
[the observed results and exact claim](docs/proof-results.md), and
[saved solver evidence](evidence/README.md).

This proves the source-level pure policy under documented toolchain/solver
assumptions. It does not prove authentication, database atomicity, crash recovery,
or native machine code. Baseline provenance must be enforced by the caller; a
baseline editable alongside the implementation is not protected by itself.

## Explore the toolchain

### Verified chunks and measurable feedback

Contract-based proofs are now available with `--modular` on `prove`, `baseline`,
`chunk`, and `merge`. Callees are checked independently; callers use their published
guarantees. Weak contracts cause a distinct `contract-insufficient` failure rather
than a fabricated runtime counterexample. See [modular verification](docs/modular-verification.md).

Function-level chunks bind a single body change to an exact base and trusted
contract snapshot. Disjoint chunks merge structurally, then the **complete combined
program is re-proved**. Overlapping edits, stale bases, tampering, and combined
invariant violations are rejected. Output publication never overwrites existing
files. This is a semantic change gate, not a general Git merge driver.

```sh
target/debug/gilt chunk base.gilt candidate.gilt \
  --baseline trusted.json --out change.chunk.json --json
target/debug/gilt merge base.gilt first.chunk.json second.chunk.json \
  --baseline trusted.json --out merged.gilt --json
python3 scripts/chunk_demo.py --out target/chunk-demo
cargo run --locked --release -- bench-workflow benchmarks/changes.json \
  --rounds 5 --out target/workflow-benchmark.json
```

The measured fixed workload saw approximately **29% lower verification latency**
and **34% fewer solver queries** with session-local reuse. Proof verification caught
all three seeded regressions; existing example tests missed them. This measures
the feedback machinery, not actual agent productivity. See
[chunk semantics and benchmark results](docs/verified-changes.md).

See [compiler profiling and bootstrapping](docs/profiling.md) for per-function
proof costs, edit-cycle measurements and the lexer rules written in gilt.

### Recovery guarantees under an explicit model

`examples/recovery.proof` proves all-or-nothing restoration, balance conservation,
authorization preservation, and idempotent replay over **2^322 combinations** of
observed balances, journal inputs, and flags. It assumes an intact journal and an
atomic durable commit record; a real storage implementation is still required.

```sh
target/debug/gilt prove examples/recovery.proof \
  --baseline examples/recovery.contracts.json --json
```

See [the assurance inventory and recovery assumptions](docs/assurance.md).

### Original finite-domain experiment

Requires Rust and Cargo. This is an executable language/toolchain experiment,
not a production-ready language or a decision to replace Rust.

```sh
cargo run --locked -- test examples/counter.proof --json
cargo run --locked -- check examples/broken.proof --json
cargo run --locked -- fmt examples/counter.proof --check
cargo run --locked -- lint examples/counter.proof
cargo run --locked --release -- bench examples/counter.proof --json
cargo run --locked -- lsp
```

The deliberately broken example exits unsuccessfully and reports `x = 255` as
an overflow counterexample. The valid example verifies both increment functions
over their entire input domains and runs two boundary tests.

Implemented today:

- A Rust-written parser, type checker and interpreter for pure functions with
  `u8`, `u64`, `bool`, `Option`, `Result`, exhaustive `match`, acyclic calls,
  contracts and arbitrary-precision specification integers.
- Exhaustive small-domain verification plus symbolic verification through Z3.
- One CLI with `prove`, `baseline`, `check`, `test`, `fmt`, `lint`, `bench`, and
  `lsp` entry points. `gilt skills` prints the bundled [agent skill](skills/gilt/SKILL.md).
- Canonical contract-baseline comparison and source-bound solver evidence export.
- Verified function-body chunks, deterministic structural composition, and combined
  proof gates; in-process exact-query reuse with always-rerun tests.
- Reproducible feedback benchmarks and an explicit journal-recovery policy model.
- Versioned JSON diagnostics, concrete counterexamples, and nonzero failure exits.
- A stdio LSP for `.gilt` and `.proof` files with document formatting, function symbols
  and contracts, and versioned diagnostics with structured counterexamples.
  A verification limit warning means the proof is still open. Run `gilt prove`
  to check full-width domains.
- Deterministic formatting for comment-free files, two specification lints, and
  an initial interpreter benchmark harness.
- Regression tests and CI for the toolchain itself.

The `check` verifier enumerates **every** input combination, rather than sampling, with
a limit of 65,536 combinations per function. Larger domains are inconclusive and
fail the check. This establishes properties of the interpreter's finite-language
semantics, trusting the toolchain implementation. `prove` handles larger domains
symbolically, with fail-closed solver errors and timeouts. Neither is an independently
checked proof certificate or a guarantee about native machine code.

See [language semantics and limitations](docs/language.md) for the exact scope.

### Next milestones

1. Enforce baseline provenance through protected CI policy, and improve diagnostics
   for explicitly reviewed guarantee changes.
2. Extend the pure-policy demonstration to a realistic application and measure against existing Rust verification
   tools before choosing a long-term language foundation.
3. Extend the implemented modular verification with richer reusable specifications
   and independently checked proof certificates.
4. Richer LSP features, comment-preserving formatting, property-based tests, and
   benchmark regression comparisons.
5. Extend finite-domain native validation to full-width programs and runtime
   performance evaluation, retaining precise source-to-binary assurance limits.

### Additional evidenced gates

- [Six-task Rust/Verus comparison](docs/calibration.md): all 32 supported trials
  passed; gilt covered 4/6 tasks versus 6/6 for Rust and Verus. No productivity
  advantage for the new language was established.

- [Actual agent trials](docs/agent-trials.md): both feedback modes repaired 6/6
  tasks on the first proposal; no productivity advantage was measured.
- [Durable store](docs/durable-storage.md): paired-state journal with crash-step,
  corruption, retry and concurrent-writer checks; `gilt store` exposes the demo.
- [Native validation](docs/native-validation.md): `gilt native-check
  examples/native.proof --out <new-directory>` compiles and checks every admitted
  finite-domain input against the interpreter (99,200 cases in the saved example).

### Develop

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
# With Z3 configured and GCC installed, run all required integration tests:
cargo test --locked -- --include-ignored
```

## Direction

Make verified change practical at agent speed. Contracts, invariants, effects,
and explicit trust boundaries should let developers and agents change an
implementation without silently weakening its guarantees.

Verification establishes properties relative to specifications and assumptions;
it does not establish that those specifications capture every intended behavior.
Tests, benchmarks, and specification review remain essential.

The language foundation is still open. Evaluate a verified Rust subset before
committing to a new language and compiler. A new language must demonstrate a
substantially better development workflow than existing tools.

## First-class toolchain requirements

These describe the target product; the initial implementations above cover only
a subset. The complete toolchain must include:

- **Language server (LSP):** diagnostics, navigation, completion, rename, and
  contract-aware feedback, including verification status and failed obligations.
- **Testing:** unit, integration, documentation, and property-based testing, with
  reproducible seeds and useful failure reports. Tests complement proofs and
  exercise external boundaries and specifications.
- **Benchmarking:** a standard harness for runtime benchmarks, baselines, and
  regression reports. Track compiler and incremental verification performance
  as toolchain benchmarks too. Measurements are not proofs of resource bounds.
- **Linting:** actionable correctness, maintainability, and specification-quality
  diagnostics. Distinguish advisory lints from mandatory verification failures.
- **Formatting:** a deterministic, canonical formatter with a check-only mode for
  CI. Formatting must preserve program meaning.
- **Verification:** contracts, invariants, explicit effects, and visible trusted
  assumptions, with incremental checking. Unknown results and timeouts must never
  count as successful proofs.

## Integration principles

- Provide one official CLI with consistent configuration and exit semantics.
- Share parsing, name resolution, type information, and source locations across
  tools so editor, local CLI, and CI results agree for the same inputs.
- Support both human-readable output and a versioned machine-readable protocol
  for agents, including failed obligations and counterexamples when available.
- Keep editor feedback responsive; associate asynchronous verification results
  with the exact source revision so stale results cannot appear current.
- Make checks reproducible through pinned toolchains and dependencies, recorded
  verification settings, and explicit environmental assumptions.
- Compare changes against a protected contract baseline. Changes to guarantees,
  capabilities, or trusted assumptions must be visible separately from changes
  to implementations; repository policy controls their authorization.
- Treat passing tests, successful proofs, clean lint results, and performance
  measurements as distinct evidence, rather than one ambiguous safety badge.

## Adoption test

Demonstrate an agent implementing and refactoring a realistic application while
the toolchain checks declared authorization, isolation, and transaction
invariants. Compare with Rust plus tests and existing verification tools on
successful changes, escaped defects, verification latency, runtime performance,
and human specification effort.
