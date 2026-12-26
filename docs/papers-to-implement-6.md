# Papers to implement in gilt, part 6

## 1. Measure the cost of unrelated proof constraints

[KLEE: Unassisted and Automatic Generation of High-Coverage Tests for Complex Systems Programs](https://www.usenix.org/legacy/event/osdi08/tech/full_papers/cadar/cadar.pdf),
Cristian Cadar, Daniel Dunbar and Dawson Engler, OSDI 2008.

**Published mechanism.** Under "Constraint Independence", KLEE groups
constraints by shared symbolic variables and drops groups unrelated to a
query. This differs from [reusing admission checks](papers-to-implement-5.md#reuse-admission-checks-across-body-edits)
across edits.

**gilt experiment.** In the sibling
`language-benchmarks/results/report.md` run of 2026-12-26, prefix reversal
took 64.84 ms to build with runtime checks and 107.23 ms with proof.
Separate proof took 43.40 ms for 71 obligations. Both builds emitted
identical C. gilt already [starts Z3 once](../src/runtime/proof.rs#L40-L74)
and [scopes each goal](../src/runtime/proof.rs#L117-L143).

I put [array fill](../examples/array_fill.gilt) before prefix reversal,
renamed its locals and used arguments 3 and 4 for fill. I timed the
generated SMT scripts with Z3 4.16.0 in 12 rounds, reversing the order
each round. Each script started a fresh process. Times exclude the compiler.

| Script | Goals | Median ms | Maximum ms |
| --- | ---: | ---: | ---: |
| Fill | 30 | 21.44 | 23.16 |
| Reversal | 71 | 37.90 | 42.73 |
| Combined | 101 | 45.48 | 50.11 |
| Fill, `(reset)`, reversal | 101 | 55.02 | 66.14 |

Every answer was `unsat`. Replacing fresh variables and equality assertions
with `define-fun` also increased the combined median to 69.04 ms. Keep
the current encoding and shared context. A reset loses solver state, so
I also tried filtering the assertions for each goal. I walked backward
through assignments and range constraints, kept the transitive dependencies
of each goal and shared the common assertion prefix between adjacent goals.
This keeps path conditions intact. It can retain unrelated facts inside
one path condition.

Across 12 alternating pairs the filtered scripts took longer on every
passing case. Median solver time rose from 22.38 to 25.54 ms for fill,
35.67 to 40.82 ms for reversal, 42.72 to 50.51 ms for the combined program
and 20.16 to 21.51 ms for nested loops. Both scripts rejected unchecked
increment of an arbitrary `u64` at the first goal. The unfiltered fill run
had a 983.49 ms outlier. These exploratory runs overlapped other work.
Keep the simpler implementation.

**Decision test.** Accept a reduced query only on `unsat`. Otherwise retry
the full query, since a dropped assumption can produce a false alarm.
Compare alternating cold runs on [fill, nested loops and failing cases](../tests/runtime.rs#L94-L211)
and the sibling `language-benchmarks/kernels/reverse.gilt` program.
Require the same verdicts and first failing locations. Keep the change only
if median proof time falls across workloads without a build p95 regression.

## 2. Defer loop bounds check removal

[LLVM's loop predication pass](https://github.com/llvm/llvm-project/blob/main/llvm/lib/Transforms/Scalar/LoopPredication.cpp#L9-L50)
describes how to guard a whole loop and why assuming the original check
succeeds can make the transformation unsound.

**Decision test.** The same report records 181.29 ms for runtime-only
Fannkuch. It gives no breakdown for [checked indexing](../src/runtime.rs#L24).
Inspect optimized machine code and profile several array workloads first.
If checks survive and cost time, try a guarded fast path for unit-stride
loops with a stable upper bound. Keep the checked loop as fallback so a
late failure preserves earlier writes and output. Test zero trips, exact
capacity and one past capacity. Leave [verified builds checked](../tests/runtime.rs#L94-L125)
and avoid special cases for a particular permutation or array size.
