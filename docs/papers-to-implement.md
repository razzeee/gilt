# Papers to implement in gilt

Start with contract adequacy. In the [browser follow-up](browser-agent-value-followup-results.md#frozen-follow-up-results),
both groups received the guarantees and passed all eight trials on their first
proposal. That leaves two questions open. Would we catch an agent writing a
weak guarantee? When a proposal fails, what information helps the agent fix it?
Try the solver change separately so its timing is easy to interpret.

The experiments and decision criteria below are proposals. No new trials or
benchmarks were run for this note.

## 1. Find behavior a passing contract leaves open

[IronSpec: Increasing the Reliability of Formal Specifications](https://www.usenix.org/system/files/osdi24-goldweber.pdf),
Eli Goldweber, Weixin Yu, Seyed Armin Vakil Ghahani and Manos Kapritsos,
OSDI 2024.

**Published result.** Sections 4.3.1 through 4.3.4 describe mutating the
specification, filtering redundant and vacuous changes, then checking the
original proof again. Section 5.3.4 credits mutation hints with finding bugs
in two verified codebases. The authors classified 13 of 61 surviving mutations
as false positives because the flexibility was intentional.

**Local gap.** [Baseline checks](../tests/proofs.rs#L11-L40) protect a contract
once chosen. [Lint](../src/engine.rs#L576-L599) flags missing and trivial
guarantees. A clause like `result >= x` can still leave room for a wrong answer.
For example, the [arithmetic corpus](../tests/proofs.rs#L186-L187) includes a
saturating increment with that guarantee. Returning `x` also satisfies it.

**First change.** Add an advisory check for verified, call-free `u8` functions
with one input and comparison-only contracts. Try replacing `<=` or `>=` in a
postcondition with `==`. Keep the precondition fixed. Enumerate admitted inputs
and in-range results independently of the body. Require at least one admitted
input, no newly allowed pair and at least one excluded pair. Then recheck the
unchanged body against the candidate in memory. Report a surviving change with
one excluded pair. For `{ x }` and `result >= x`, the old contract allows
`x = 0, result = 1`. Label this as permitted behavior, never a replayed failure.
Leave the protected baseline and acceptance decision alone.

**Decision test.** Pair identity functions with weakened equality guarantees
and functions whose owners explicitly permit any nondecreasing result. Freeze
those intent labels before review. Compare lint alone with lint plus hints on
missed weakenings, unnecessary edits and review time. Keep hints only if they
reduce misses without increasing unnecessary edits. Include the saturating
increment as a known miss: equality fails at zero. Silence cannot certify
adequacy.

## 2. Show the branch that produced a failing result

[Laurel: Unblocking Automated Verification with Large Language Models](https://arxiv.org/pdf/2405.16792v2),
Eric Mugnier et al., [OOPSLA 2025](https://doi.org/10.1145/3720499).

**Published result.** Section 3 uses the failed obligation and control flow to
choose an assertion location. In sections 6.2 and 6.3, figure 9, a placeholder
alone solved 34.4% of DafnyGym tasks within ten attempts. The baseline solved
6.2%. Adding the error message to the placeholder yielded 26.2%. These tasks
involved a missing Dafny assertion. The experiment gives no success rate for
repairing executable expressions.

**Local gap.** The [interpreter](../src/engine.rs#L469-L481) reports the failed
`ensures` span. [Concrete replay](../src/symbolic.rs#L739-L759) attaches the
inputs. For [debit](../examples/transfer.proof#L7-L12), the agent still has to
work out which arm ran and what it returned.

**First change.** For a replayed postcondition failure in a function with a
top-level `if`, record the guard span, its value, the selected arm span and
the actual result during [body evaluation](../src/engine.rs#L346-L358).
Keep the failed clause as the primary [diagnostic](../src/lib.rs#L18-L26).
Show the executed arm as one place to inspect. A bad guard can select a correct
arm. Skip this hint for [abstract failures](modular-verification.md#weak-contracts-and-counterexamples)
and never evaluate the untaken arm.

**Decision test.** Seed separate guard and arm errors in transfer policies.
Check the reported branch against replay, including an untaken arm that would
underflow. On held-out policies, give fresh sessions the same broken body and
either today's JSON or JSON with the trace. Fix the model, token budget and
one repair attempt. Count only repairs that pass the protected proof and hidden
tests. Keep the trace if it improves the overall count without reducing guard
repairs. Report input tokens separately. Seeded failures measure repair under
those faults, not their frequency in agent work.

## 3. Share one Z3 process for two inline checks

[Programming Z3](https://theory.stanford.edu/~nikolaj/programmingz3.html#sec-incrementality),
Nikolaj Bjørner, Leonardo de Moura, Lev Nachmanson and Christoph Wintersteiger,
[2019](https://doi.org/10.1007/978-3-030-17601-3_4).

**Published mechanism.** Sections 4.1 and 4.2 explain how `push` and `pop`
scope assertions. The authors describe a default switch to an incremental
solver on subsequent checks. This tutorial establishes the mechanism. Whether
it improves gilt latency needs measurement.

**Local gap.** The [session cache](../src/symbolic.rs#L560-L585) reuses exact
answers. On two misses, [the proof loop](../src/symbolic.rs#L708-L716) starts
[separate processes](../src/symbolic.rs#L314-L383) even though inline admission
and violation [share a prefix](../src/symbolic.rs#L490-L517).

**First change.** Have the encoder return that prefix and two assertions.
On two inline misses, send the prefix once, push, assert admission, check,
pop, then assert violation and check. Retaining admission would hide failures
in the precondition itself. Keep both standalone queries for replay and cache
keys. Require exactly two valid replies before caching any answer. Preserve
output limits and deadlines, leave `unknown` uncached and reject malformed
output. Keep single misses, model retrieval and [modular admission](modular-verification.md#acceptance-rules)
on their existing paths.

**Decision test.** Compare against today's cache with the same Z3 version on
[transfer](../examples/transfer.proof) and the [generated arithmetic cases](../tests/proofs.rs#L166-L203).
Include `requires 1 / x > 0` to catch a missing `pop`, plus truncated and extra
solver replies alongside the [failure tests](../tests/proofs.rs#L107-L130).
Require identical proof classifications, successful replay of every concrete
failure and no acceptance on protocol errors. Measure process starts, bytes
sent and median and 95th percentile proof time for cold runs and repeated edits
separately. Adopt only if cold median time falls without a regression in
95th percentile edit time or more inconclusive results.

## 4. Keep document symbols available while editing

[Tree-sitter's research list](https://tree-sitter.github.io/tree-sitter/#underlying-research)
includes two relevant sources. Tim A. Wagner and Susan L. Graham describe how
to reuse unchanged subtrees in [*Efficient and Flexible Incremental Parsing*](https://harmonia.cs.berkeley.edu/papers/twagner-parsing.pdf),
1998, sections 3 and 4. Tim A. Wagner covers history-sensitive error recovery in
[*Practical Algorithms for Incremental Software Development Environments*](https://www2.eecs.berkeley.edu/Pubs/TechRpts/1997/CSD-97-946.pdf),
chapter 8, dated March 1998 in the PDF. Neither establishes how well a new
grammar will recover on gilt files.

**First change.** A single parse error makes [document symbols](../src/lsp.rs#L169-L183)
return `null`. Try an optional `.proof` Tree-sitter grammar for symbol recovery.
Keep [`.vts` record syntax](../src/web_records.rs#L210-L234) separate. On edits, [update the
old tree before reparsing](https://tree-sitter.github.io/tree-sitter/using-parsers/3-advanced-parsing.html).
Query both [`(ERROR)` and `(MISSING)`](https://tree-sitter.github.io/tree-sitter/using-parsers/queries/1-syntax.html)
and omit damaged declarations. Keep the compiler as the sole authority for
verification.

**Decision test.** Add [corpus cases](https://tree-sitter.github.io/tree-sitter/creating-parsers/5-writing-tests.html)
for [precedence and associativity](../src/syntax.rs#L381-L405). Require matching
expression grouping, function spans and name spans on valid examples. Delete
the semicolon after [debit's second guarantee](../examples/transfer.proof#L9).
Require the correct names and updated ranges for `can_transfer` and `credit`,
no invented symbols, and a compiler error. Restore the semicolon and require
the same symbols and ranges as a fresh parse.
