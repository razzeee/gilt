# Papers to implement in gilt, part 4

Start with modular queries. Adding an unrelated function changes the text
we send to Z3 for every existing function. We can test the fix by comparing
query bytes before measuring time. All five experiments below are proposals.

## 1. Declare only the callees a query uses

[Build Systems à la Carte](https://www.microsoft.com/en-us/research/wp-content/uploads/2018/03/build-systems.pdf),
Andrey Mokhov, Neil Mitchell and Simon Peyton Jones, ICFP 2018.

**Published mechanism.** Section 4.2.2 records the dependencies a task
actually used and their values or hashes. The rebuilder checks that record
to decide whether the previous output still holds.

**Local gap.** The [modular encoder](../src/symbolic.rs#L450-L493) declares
every function in each violation query. The [cache key](../src/symbolic.rs#L560-L578)
includes the entire query and solver version.

**First change.** Record each symbol as the encoder constructs a
[modular call](../src/symbolic.rs#L174-L196), including calls inside contracts.
Emit just those declarations in name order after encoding all clauses.
Keep the [callee proof gate](../src/symbolic.rs#L733-L761) and concrete
admission checks. This still pays the cost of encoding on every run.

**Decision test.** Prove the [lexer](../bootstrap/lexer.proof) twice in
one modular session. Add an independent, valid function before the second
run. Require identical bytes and eight cache hits for the four old functions.
Then break `digit` while keeping its contract. Require `identifier_continue`
to be blocked even with its old answer in memory.

## 2. Share repeated SMT definitions

[Type-Safe Modular Hash-Consing](https://usr.lmf.cnrs.fr/~jcf/publis/hash-consing2.pdf),
Jean-Christophe Filliâtre and Sylvain Conchon, ML 2006.

**Published mechanism.** Sections 1 and 2.1 describe how a constructor
looks up an equal value before allocating another one. Each distinct value
gets a unique integer tag. Parents can compare shared children by identity.

**Local gap.** [`bind`](../src/symbolic.rs#L62-L70) always emits a fresh
definition. Even [leaf expressions](../src/symbolic.rs#L84-L96) get
[bindings for both value and safety](../src/symbolic.rs#L209-L212).

**First change.** Within one encoder, map each exact pair of SMT sort and
right-hand side to the first name `bind` assigned it. Keep counting every
expression visit. Keep each call's guarded assumptions.

**Decision test.** Encode `digit(x) || digit(x)` inline with the contract
`result == digit(x)`. Require fewer definitions and fewer query bytes than
today. Prove the contract and check all 256 inputs. Then change only the
second call to `digit(y)`. Require both Z3 and exhaustive execution to find
a violation, for example `x = 0, y = 48`.
The table costs memory. Measure peak compiler memory on a source with few
repeats before claiming a memory saving.

## 3. Keep frequent proofs across cache eviction

[FIFO Queues are All You Need for Cache Eviction](https://jasony.me/publication/sosp23-s3fifo.pdf),
Juncheng Yang, Yazhuo Zhang, Ziyue Qiu, Yao Yue and K. V. Rashmi, SOSP 2023.

**Published mechanism.** Section 4.1 and Algorithm 1 describe S3-FIFO.
A small queue filters new entries. A main queue retains reused entries.
A ghost queue remembers evicted keys without their data. A ghost hit sends
the newly fetched entry to the main queue.

**Local gap.** [`remember`](../src/symbolic.rs#L580-L589) clears all 4,096
entries on the next insertion, including answers used on the previous check.

**First change.** Replay session keys in a test against both policies.
Give S3-FIFO 410 small and 3,686 main slots. Keep only fingerprints in
the ghost queue. Require an exact resident key match to return an answer.
Exclude `unknown` under both policies.

**Decision test.** Replay the eight lexer keys after every 64 new one-use
keys for 128 rounds. Require fewer lexer misses than clearing the cache.
Force a ghost fingerprint collision and require a miss. Report retained
key and answer bytes separately from queue metadata. Equal entry counts
do not bound memory when query lengths vary.

## 4. Bound interpreter work per test

[Functional Big-step Semantics](https://cakeml.org/esop16.pdf),
Scott Owens, Magnus O. Myreen, Ramana Kumar and Yong Kiam Tan,
[ESOP 2016](https://cakeml.org/publications.html).

**Published mechanism.** Section 2.3 threads a clock through the interpreter
state. The example decrements it on loop re-entry and returns a distinct
timeout at zero. This lets the authors define a total evaluator in logic.

**Local gap.** The [64-edge limit](../src/engine.rs#L243-L275) bounds call
depth. A function can still call the next function twice at every level.

**First change.** Give each [executable test](../src/engine.rs#L574-L590)
one counter. Charge one unit per executed [call](../src/engine.rs#L423-L449).
Pass the remaining budget through arguments, preconditions, bodies and
[postconditions](../src/engine.rs#L460-L483). Exhaustion must fail the run.

**Decision test.** Let `f0()` return true. Define `f1()` as `f0() && f0()`
and repeat the pattern through `f3()` with no contract calls. A test of `f3()`
must finish with 15 units and exhaust 14. `true || f3()` must finish with
zero. This counts calls only. A single large integer operation can still
consume substantial time.

## 5. Prove a scanner loop stops within its bound

[A Tool for Checking ANSI-C Programs](https://www.kroening.com/papers/tacas2004.pdf),
Edmund Clarke, Daniel Kroening and Flavio Lerda, TACAS 2004.

**Published mechanism.** Section 2.1, step 2, copies the loop body a fixed
number of times. Each copy checks the guard. A final assertion requires
the guard to be false, so a short bound cannot silently truncate execution.

**Local gap.** Rust still [skips whitespace](../src/syntax.rs#L105-L115).
The [bootstrap plan](profiling.md#bootstrap-checks) calls for iteration and
indexed storage. The [language](language.md#syntax-and-types) has neither.

**First change.** Generate a test fixture in today's expression language.
Use four `u8` bytes and a length at most four. Select a byte with nested
`if` expressions. Start at offset zero. Each step advances only when
`i < len && whitespace(byte_at(i))`. Require the negated guard at the
returned offset as a separate postcondition.

**Decision test.** Require the symbolic proof to pass with four steps.
With three steps and four spaces, require a failure of the final guard.
Compare offsets with Rust for every length and every space/letter pattern.
This tests the stopping rule on a fixed window. It leaves arbitrary buffers
and safe indexing open.
