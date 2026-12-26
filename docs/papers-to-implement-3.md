# Papers to implement in gilt, part 3

Start with counterexample reuse. One input can rule out several repairs before
the agent asks for another proof. We can measure the saved solver calls without
changing the model or the language.

These are proposed experiments. I ran no repair trials. For agent comparisons,
pair the same broken programs in fresh sessions. Fix the model, token budget
and one revision. Count only repairs that pass the protected proof and hidden
tests.

## 1. Reuse a counterexample across candidate repairs

[Combinatorial Sketching for Finite Programs](https://people.csail.mit.edu/asolar/papers/asplos06-final.pdf),
Armando Solar-Lezama, Liviu Tancau, Rastislav Bodik, Vijay Saraswat and Sanjit
Seshia, ASPLOS 2006.

**Published mechanism.** Section 5.4 and figure 4 describe two SAT solvers.
One finds a completion that works on the accumulated inputs. The other checks
it on all inputs and returns a new counterexample if it fails.

**First change.** The [verifier](../src/symbolic.rs#L789-L805) already replays
concrete failures. Try a fixed list of operator replacements in a single
call-free function with no precondition. Before [proving each body](../src/workflow.rs#L101-L107),
run it on every replayed input for that function. Skip candidates that fail
execution. Stop on an inconclusive proof. Only a protected proof can select
a repair.

**Decision test.** For `fits(x: u8, y: u8)` with `ensures result == (x <= y);`,
try `<`, `>`, then `<=`. The first failure requires equal inputs, which also
rule out `>`. Require the same repair as exhaustive search and two proof
attempts instead of three. Remove `<=` and require "no candidate passed".
That conclusion covers only the supplied list.

## 2. Show both values in a failed equality test

[Teaching Large Language Models to Self-Debug](https://arxiv.org/pdf/2304.05128v2),
Xinyun Chen, Maxwell Lin, Nathanael Schärli and Denny Zhou, 2023 preprint.

**Published mechanism.** Section 3 and figure 5 distinguish a correctness
verdict from feedback that includes the failed test's execution results.
The paper does not isolate the effect of displaying two operand values.

**First change.** [The test runner](../src/engine.rs#L574-L591) names a false
test. For a top-level `==`, retain the [values already evaluated](../src/engine.rs#L356-L367)
and attach `left` and `right` to the failure. Either side can be a call.
Preserve evaluation order and propagate errors before reporting a mismatch.

**Decision test.** Give `inc(x: u8)` the weak guarantee `result >= x` and the
body `x`. Require `inc(4) == 5` to report `4` and `5`, and the reversed test
to swap them. A division by zero must still report arithmetic failure. Compare
the two diagnostic formats on held-out weak contracts. Keep the values only
if more agents repair the body with the tests fixed.

## 3. Ask what fits a deleted argument

[Hazelnut: A Bidirectionally Typed Structure Editor Calculus](https://arxiv.org/pdf/1607.04180v5),
Cyrus Omar, Ian Voysey, Michael Hilton, Jonathan Aldrich and Matthew A. Hammer,
extended version, 2019.

**Published mechanism.** Sections 3.3.5 and 3.3.6 define variable insertion
and deletion. Deletion leaves an empty hole. An incompatible variable can
remain inside a non-empty hole while editing.

**First change.** In a validated body, let an agent select one call argument
by its [expression range](../src/syntax.rs#L358-L388). Treat the range as a
hole in memory. Return the [callee's parameter type](../src/engine.rs#L109-L124)
and matching [caller parameters](../src/engine.rs#L297-L316). Keep the source
intact and require a complete expression before checking a replacement.

**Decision test.** In [debit](../examples/transfer.proof#L7-L12), selecting
the last argument of `can_transfer` should yield only `authorized`. Selecting
the third should yield `sender`, `recipient` and `amount`. Compare the list
with independent substitutions of every parameter followed by validation.
Require exact agreement. Substituting `sender` for `amount` must still fail
proof. Type alone cannot distinguish the two.

## 4. Reject impossible prefixes of a generated guard

[Synchromesh: Reliable Code Generation from Pre-trained Language Models](https://arxiv.org/pdf/2201.11227v1),
Gabriel Poesia et al., 2022 preprint.

**Published mechanism.** Sections 3.2 and 3.3 restrict sampling to tokens
that leave a prefix with a valid continuation. A model token can span several
language tokens or end inside one.

**First change.** For a guard over two `u8` parameters `x` and `y`, offer
only `x < y` and `x <= y`. Check each proposed text fragment against both
strings before appending it. Allow termination only on a complete match.
Use the [ordinary checker](../src/engine.rs#L91-L107) on the finished body.

**Decision test.** Try every split of both strings. Accept `x <` followed
by `= y` or ` y`, reject `x <` followed by `= z`, and forbid stopping at
`x <`. Require the proof to reject `<` when equality must take the true
branch. This tests token boundaries for a fixed menu. It excludes other
valid guards and says nothing about general parser coverage.

## 5. Retrieve a helper contract after the first draft

[RepoCoder: Repository-Level Code Completion Through Iterative Retrieval and Generation](https://arxiv.org/pdf/2303.12570v3),
Fengji Zhang et al., 2023 preprint.

**Published mechanism.** Section 2.2 adds generated code to the next
retrieval query. The draft can identify relevant snippets even when the
completion is wrong. Section 5.2 evaluates function completion.

**First change.** Reuse the [body replacement loop](../src/workflow.rs#L55-L69).
For a parseable draft, collect [calls in the body alone](../src/engine.rs#L206-L235).
Return the first named helper's signature and contract from the trusted base.
For example, a draft of `debit` that calls `can_transfer` gets
[its authorization and balance rules](../examples/transfer.proof#L1-L5).
Omit helper bodies. An invented name gets no match.

**Decision test.** Give both groups the same draft and a budget of one
helper contract. Compare draft lookup with the nearest preceding helper on
files where the relevant declaration is sometimes adjacent and sometimes
distant. Include drafts that call the wrong helper. Keep lookup only if
it improves distant repairs without reducing the total. Count missed lookups
separately. A draft that omits the call gives this method no search term.
