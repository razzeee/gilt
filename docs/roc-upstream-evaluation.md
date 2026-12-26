# Roc as a comparator for checked state transitions

Roc is a useful baseline for expressing and testing a pure transition. A
passing `expect` answers a different question from a verified postcondition:
did this expression evaluate to `True`, or does the transition satisfy the
contract for every admitted input? This is a source review of upstream
[`2eadd079`](https://github.com/roc-lang/roc/tree/2eadd079b252dc3b347e2531f2f23a538971e803),
not a local compiler or performance result.

**What the compiler checks.** Records can model state, tag unions distinguish
events or errors, and `match` reports missing cases on known types. Inferred
types distinguish pure (`->`) from effectful (`=>`) functions. These checks
can catch an omitted event handler, but a handler returning the wrong
well-typed state still needs a behavioral check. The [new compiler
tutorial][tutorial] illustrates each mechanism; the [design FAQ][types]
explicitly rules out dependent and refinement types.

**What `expect` checks.** `roc test` evaluates top-level Boolean expectations
in the selected files and their local imports. The [tutorial][tutorial]
also documents inline expectations as debug/test checks skipped in
`--opt=speed` builds. For example, checking that a stale response leaves
state unchanged for one request ID says nothing about another ID. Exhaustive
enumeration can establish the property for a genuinely finite domain, but
then domain coverage is part of the argument. The reviewed sources document
no built-in solver that establishes this invariant for arbitrary inputs.

**Maturity and tooling.** The [reviewed README][status] labels the compiler
not yet ready for 0.1; the [published release candidate](https://github.com/roc-lang/roc/releases/tag/0.1.0_RC1)
is the concrete version used below. Its [tutorial][tutorial] directs users to a nightly, distinguishes
current syntax from alpha-4, and documents `roc check`, `roc test`, `roc fmt`
and `roc repl`. Compilation is deliberately nonblocking: execution can
proceed despite type diagnostics, with a nonzero exit. Pin the compiler and
platform together and record exit status rather than treating program output
as evidence that checking passed.

**Wasm and interop.** There are two distinct pieces of evidence: upstream's
[Wasm regression fixtures][wasm] exercise compiled Roc programs against a
test host and Bytebox; its [browser playground][playground] runs the compiler
itself in Wasm. Neither demonstrates a browser application's DOM or storage
integration. Roc targets [machine code and Wasm, rather than JavaScript][targets].
Each application has [one platform][platform], whose host decides when Roc
runs and which I/O primitives it may call. [`roc glue`][glue] generates
C, Rust or Zig bindings from checked platform metadata, including layout and
ownership information. For a browser comparison, count the work to marshal
one real event into the module and apply its result in JavaScript separately
from writing the pure transition. A green Roc unit test measures only the latter.

## Local matched check

On Linux x86-64, used the official RC1 archive (SHA-256
`043c426ea85dcdbd427951eaed246f0c10c171d988f2598782233a6dae43379d`),
the local checked-binding gilt-web build and Z3 4.15.4. Run `cargo build --locked
--bin gilt-web`, then `python3 scripts/compare_roc_search.py --roc /path/to/roc`
with `GILT_Z3` set. Inputs: the existing browser search contract and
`examples/roc-comparison/Search.roc`. Both implementations passed identical examples
of a current, stale, cancelled and full-width stale completion.

Removing the activity check type-checked in Roc but failed its examples; gilt-web
rejected the body with a counterexample before emitting JS. Excluding ticket 1
from otherwise valid completions type-checked and passed those four examples in
Roc. Adding the missing example caught it. Proof-web rejected it without any new
example. These were deliberately selected edits, not a measured defect rate.
No fresh agent-cost trials, performance benchmark or Roc browser build were run.

[tutorial]: https://github.com/roc-lang/roc/blob/2eadd079b252dc3b347e2531f2f23a538971e803/docs/mini-tutorial-new-compiler.md
[status]: https://github.com/roc-lang/roc/blob/2eadd079b252dc3b347e2531f2f23a538971e803/README.md
[types]: https://www.roc-lang.org/faq#advanced-types
[platform]: https://www.roc-lang.org/faq#multiple-platforms
[targets]: https://www.roc-lang.org/faq#other-compilation-targets
[wasm]: https://github.com/roc-lang/roc/blob/2eadd079b252dc3b347e2531f2f23a538971e803/test/wasm/README.md
[playground]: https://github.com/roc-lang/roc/blob/2eadd079b252dc3b347e2531f2f23a538971e803/src/playground_wasm/README.md
[glue]: https://github.com/roc-lang/roc/blob/2eadd079b252dc3b347e2531f2f23a538971e803/src/glue/README.md
