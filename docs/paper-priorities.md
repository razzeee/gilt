# Which research ideas to implement

## Next experiments

First strengthen the [scanner contract](papers-to-implement-5.md#2-prove-the-scanner-stops-at-the-first-non-whitespace-byte).
The current proof accepts a scanner that skips the entire input. Four
clauses ruled out this shortcut in a local test. Then try
[checked buffer reads](papers-to-implement-5.md#1-check-each-byte-read-against-its-buffer)
before generalizing the scanner to a loop.

For compiler performance, start with the [KLEE experiment](papers-to-implement-5.md#reuse-admission-checks-across-body-edits).
gilt repeats the check for an admitted input after a body edit. I reproduced
this on two equivalent implementations. In the three-candidate preview,
replay rejected one candidate, but the solver cache recorded zero hits.
Keep the change only if it preserves the proof results and improves time or
memory without slowing cold proofs.

Use the [Csmith experiment](papers-to-implement-5.md#generate-programs-for-both-targets)
to test new language constructs as they arrive. Eight generated functions
already agreed on all 2,048 inputs across the interpreter and both targets.
The next test should include faulty emitters. Agreement alone gives no
measure of how often the generator exposes compiler mistakes.

Try [delta debugging](papers-to-implement-5.md#isolate-the-edit-that-caused-a-failure)
when a failed preview contains several changes. First measure how often
agents submit such edits. A single operator change needs no reduction.

## Implementation results

The [modular test](../tests/modular.rs) preserves all eight lexer queries
after adding an unrelated function. Breaking `digit` still blocks its caller.
The [target tests](../tests/unified.rs) compare native and JavaScript output
with the interpreter on 18 search inputs per variant and 288 transfer calls.
Removing the left operand of `&&` in both the generated function and its
runtime check let three wrong answers pass. Reversing the source operands
in the body exposed the same injected fault through nine runtime failures.
The [scanner tests](../tests/bootstrap.rs) cover byte pairs and a fixed
four-byte window. Rust still controls the production scanner loop.

The [preview tests](../tests/preview.rs) try `<`, `>` and `<=` in order.
Across ten local pairs with Z3 4.16.0 and alternating run order, replay
reduced proof attempts from three to two. Median solver starts fell from
eight to five, including version checks. Median command time fell from
88.8 ms to 53.5 ms. Median compiler peak RSS was 5,808 KiB in both groups,
excluding Z3. These measurements cover one repair and one retained input.
Use `--no-replay` for the control and `GILT_PROFILE` for process counts.

## Original implementation order

1. **Keep unrelated edits out of modular queries.** The compiler used to
   declare every function in each modular violation query.
   [Record the symbols used](../src/symbolic.rs#L478-L498), including those from
   contracts. Add an unrelated function and require eight cache hits for the
   four existing lexer functions. Break a callee and require its caller to
   stay blocked. Check this in one session, since separate commands start cold.
2. **Compare both targets with the interpreter.** Start with `canPublish`
   and the 18 cases below. Require the original and the equivalent edit to
   pass. Require the faulty emitter to be caught even when its own JavaScript
   postcondition passes. Then extend the same runner to transfer boundaries.
3. **Move one scanner decision into gilt.** Verify two-byte identifier
   recognition and check every pair against Rust. The paired-input test must
   catch a source change and a separate C-only change. Then try the four-byte
   whitespace example before choosing loop syntax.
4. **Preview an edit in memory.** Bind the proposal to a source hash and
   reject stale requests. Return candidate-relative diagnostics without
   writing to disk. A successful type check must still say proof is pending.
5. **Reuse failed inputs in preview.** Run the controlled comparison below
   before retaining examples across edits. Preview supplies a place to try
   several candidates without introducing a second editing interface.

The ordering breaks ties by prerequisites and reach. Query stability benefits
existing modular sessions. Testing the outputs comes before trusting more
generated compiler code. Replay has a cheap correctness test but needs a
workflow that sees several attempts to save anyone time.

These are engineering judgments about the next experiment in this repository.
They rate the proposed change, not the paper's scientific quality. A high score
for an experiment says little about the cost of adopting an entire system.

Each score awards up to four points for addressing a current project need,
three for how much existing code we can reuse, and three for how decisively
we can test the result. The columns below show those points in that order.
For work already in the compiler, the score applies to the next unresolved
question. A prerequisite can override the score.

## Earlier rounds

The [first review](papers-to-implement.md) covers verification and editor
feedback. The [second](papers-to-implement-2.md) covers compiler trust and
editing. Both include primary sources and the limits of the original studies.

| Idea | Need | Reuse | Test | /10 | Decision |
|---|---:|---:|---:|---:|---|
| Equivalence modulo inputs | 4 | 3 | 3 | 10 | Compare the interpreter, native runner and JS on the same admitted inputs. Deliberately break a shared emitter rule in a test. |
| CakeML | 4 | 3 | 3 | 10 | Check the two-byte identifier decision against an independent scanner. This tests one bootstrap step, far short of CakeML's compiler proof. |
| SWE-agent | 4 | 3 | 2 | 9 | Preview a body edit without writing. Check for stale input before computing diagnostics. Measure time to a correct repair separately. |
| Programming Z3 | 3 | 3 | 2 | 8 | Keep paired queries. Measure warm sessions and memory before extending solver lifetime. |
| IronSpec | 3 | 3 | 2 | 8 | Measure how often audit hints flag intentional flexibility before adding more mutations. |
| Laurel | 3 | 3 | 1 | 7 | Compare trace and no-trace feedback on harder repairs with hidden grading. Keep model usage separate from proof time. |
| Wagner and Graham, incremental parsing | 2 | 3 | 2 | 7 | Keep the optional grammar. Test operator grouping and source ranges against the compiler on a larger corpus. |
| Wagner, history-sensitive recovery | 2 | 2 | 2 | 6 | Collect examples where current recovery loses correct symbols before adding history-based diagnostics. |
| Alive2 | 3 | 1 | 2 | 6 | Pilot a signedness error in one LLVM comparison if the cheaper execution checks leave an important gap. The shipped native compiler uses GCC. |
| Diverse double-compiling | 3 | 0 | 1 | 4 | Defer until the compiler can build itself through two independent routes. Keep byte reproducibility as a separate test. |

### Why these scores

- The [dual-target tests](../tests/unified.rs) run real binaries on selected
  inputs. The [finite checker](native-validation.md) cannot enumerate `u64`.
  An independent expected result matters when the JS emitter translates both
  the body and its guarantee incorrectly in the same way.
- The [bootstrap table](profiling.md#bootstrap-checks) covers individual bytes.
  Exactly 65,536 pairs fit the [exhaustive limit](language.md#exhaustive-check-test).
  A two-byte experiment can distinguish `a1` from `1a` without adding loops.
- [Body replacement](../src/workflow.rs#L49-L70) and [protected change checks](verified-changes.md)
  provide most of the mechanics for preview. Previous [agent trials](agent-trials.md#compact-feedback-result)
  had little room for improvement on first-attempt success. Seed both bad
  guards and bad branches, and include edits that need two functions to change.
- [Paired checks](profiling.md#paired-query-measurement) improved local timings
  on one workload. The [existing cache](verified-changes.md#impact-and-reuse)
  already reuses exact answers within a verifier session. A new performance
  experiment should compare against both improvements.

### Two checks on the proposed test cases

I evaluated the expected failures directly to make sure the proposed tests
can distinguish a real error. These are counts for deliberately faulty
expressions. I did not modify the compiler or run a faulty build.

- [Identifier scanning](../bootstrap/lexer.proof): the [generated table](../bootstrap/byte_classes.in)
  has 53 valid first bytes and 63 valid continuation bytes. Enumerating all
  pairs found exactly 530 where using the start rule twice truncates a valid
  identifier. Every one ends in a digit. A test that only tries letters and
  underscores misses the defect entirely.
- [Search publication](../examples/browser-search/policy.vts#L8-L11): I
  evaluated all 18 combinations of two tickets drawn from `0`, `2^63` and
  `2^64 - 1`, with both values of `active`. Dropping the left side of `&&`
  from both the implementation and its contract would silently accept three
  wrong answers, all inactive with equal tickets. Reversing the operands only
  in the body before that fault would produce nine disagreements with the
  faulty contract. Include both checks: the [current Node example](../tests/web.rs#L79)
  uses an active request with unequal tickets.

## Round 3: agent editing and repair

[The third review](papers-to-implement-3.md) describes the papers and proposed
controls. The first two changes can share the interpreter with the existing
proof path. Neither requires additional model calls to test for correctness.

| Idea | Need | Reuse | Test | /10 | Decision |
|---|---:|---:|---:|---:|---|
| Combinatorial Sketching | 4 | 3 | 3 | 10 | Replay counterexamples before another proof. Use these inputs only to reject bad candidates. |
| Teaching Large Language Models to Self-Debug | 3 | 3 | 2 | 8 | Attach both values to a failed equality test. Test the diagnostic separately from any claim about faster repairs. |
| Hazelnut | 3 | 2 | 2 | 7 | Try a read-only query for the type of a selected argument after preview can identify a stable source range. |
| RepoCoder | 2 | 3 | 1 | 6 | Compare contract lookup by draft calls against a nearby helper. Wait for multi-function examples where distance matters. |
| Synchromesh | 2 | 1 | 1 | 4 | Defer token-level constraints. A two-expression menu cannot establish that constrained generation helps with general edits. |

### First repair experiment

Take the [three comparisons](papers-to-implement-3.md#1-reuse-a-counterexample-across-candidate-repairs)
in fixed order. With `x <= y` required, `<` fails only on equality. Any
replayed example of that failure immediately rules out `>` as well. The
final `<=` candidate still needs a full proof. The predicted saving is one
proof attempt. Count actual solver processes, not just candidates: the
[current solver](../src/symbolic.rs#L591-L631) can already share a process
between two checks.

Keep the first experiment local to one unchanged contract and one function
signature. Compare search with and without replay using identical candidate
order. Include a list with no solution and one with a correct first candidate.
Require identical accepted repairs, no acceptance on an inconclusive proof
and no increase in total solver starts. Measure elapsed time and retained
bytes as the example list grows. Drop replay if it saves calls but slows
representative repairs.

## Round 4: compiler cost and bounded execution

[The fourth review](papers-to-implement-4.md) includes the source papers,
implementation sketches and negative controls.

| Idea | Need | Reuse | Test | /10 | Decision |
|---|---:|---:|---:|---:|---|
| Build Systems à la Carte | 4 | 3 | 3 | 10 | Narrow the declarations emitted for modular queries. Keep all existing callee and baseline checks. |
| Functional Big-step Semantics | 4 | 2 | 3 | 9 | Add a shared work budget before running candidate tests automatically in the editor. Distinguish exhaustion from a counterexample. |
| A Tool for Checking ANSI-C Programs | 4 | 2 | 3 | 9 | Test a four-byte scanner whose final guard proves the bound sufficient. Require three steps to fail on four spaces. |
| Type-Safe Modular Hash-Consing | 3 | 2 | 3 | 8 | Measure duplicated definitions first. Reject a change that saves solver bytes by spending excessive compiler memory on mostly unique expressions. |
| S3-FIFO | 2 | 2 | 2 | 6 | Collect realistic traces that exceed 4,096 entries before changing eviction. Compare policies under a byte budget. |

Two conditions would change the order. If preview starts executing tests,
move the work budget ahead of it. The [call-depth check](../src/engine.rs#L238-L277)
limits nesting but allows repeated calls. If most edits run in separate
processes, move modular cache work below target testing until a session can
reuse its answers. For latency experiments, report cold and repeated edits
separately, along with peak memory and retained cache bytes.
