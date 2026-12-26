# Papers to implement in gilt, part 7

Start with the timing comparison. The [benchmark command](../src/project/bench.rs#L51-L110)
keeps raw samples, reports the median and 95th percentile, and reads the
previous median. It has no way to tell how much the comparison varies
across launches. Collect launch identifiers before adding confidence intervals.

The scores rate applicability to gilt. The links point to papers,
proceedings or publisher records. Each entry proposes an experiment.
The results below cover a subset of those experiments.

## What changed

- **Timing, papers 1 to 3.** [Split](https://github.com/razzeee/language-benchmarks)
  now compares tools in the same randomized round. It reports the median
  of paired time ratios with a binomial interval. The ratio of means in
  paper 1 answers a different question about aggregate cost.
- **Energy, papers 9 and 10.** Split records child CPU time. It can read
  package energy on Linux hosts that grant counter access. Synthetic
  counters covered wraparound and nested domains. Hardware readings were
  unavailable on the test host.
- **Decimal parsing, paper 49.** The [JSON reader](../src/json.c) uses
  cached reciprocals for long decimal fractions. It keeps exact division
  when the product bounds disagree about rounding. The [runtime tests](../tests/runtime.rs)
  compare binary64 bits with Rust, including halfway values. A separate
  check compared 170,000 random decimal inputs across 17 scales with
  Python's conversion of exact fractions. All matched.

| Score | What the experiment needs |
|---|---|
| 5 | An existing workload and a direct check that can settle a current decision. |
| 4 | A small prototype, new fixture or optional counter to answer a current question. |
| 3 | A new workload, instrument or model before the comparison means much. |
| 2 | A language or execution change before users could benefit. |
| 1 | A capability outside the current design. Revisit only if that design changes. |

## Benchmark timing

### 1. Quantifying Performance Changes with Effect Size Confidence Intervals

[Kalibera and Jones](https://arxiv.org/abs/2007.10899) discuss both Fieller
and bootstrap intervals for a ratio of means. **5/5.** Add a separate
estimate of candidate mean time divided by baseline mean time. A ratio
below one favors the candidate. Keep the existing medians and p95.

Run equal work in fresh process pairs. Randomize which version runs first
in each pair. For a paired bootstrap, draw whole pairs with replacement,
then divide the two resampled means. Report the 2.5th and 97.5th percentiles,
pair count and seed. This pairing is a proposed design for gilt. Saved runs
without pair identifiers cannot support it. If builds vary, repeat builds
and resample at that level first.

Test identical pairs, a fixed doubling, and unequal baselines. For pairs
`(1, 2)` and `(9, 9)` in baseline-first order, expect `11/10`. Averaging
the two ratios gives `1.5`. Reject a zero denominator. Check empirical
coverage on simulated noisy pairs with a known ratio before treating a
nominal 95% interval as a regression signal. Two pairs test arithmetic only.

### 2. Robust benchmarking in noisy environments

[Paper](https://arxiv.org/abs/1608.04295) · **5/5.** Compare the paper's
minimum estimator with the current median on a tiny interpreter predicate.
Sweep evaluations per timer read and inject occasional delays. Track the
error against a long batch. A minimum describes favorable conditions and
can hide delays that users experience.

### 3. Rigorous benchmarking in reasonable time

[Paper](https://doi.org/10.1145/2491894.2464160) · **5/5.** Spend the same
time budget on more native builds, more launches per build or more calls
per launch. Choose the allocation with the narrowest interval on a held-out
run. Rebuilding identical bytes cannot measure code layout variation.

### 4. Statistically rigorous java performance evaluation

[Paper](https://doi.org/10.1145/1297027.1297033) · **4/5.** Keep separate
summaries for variation within and between WebAssembly runner processes.
Compare ten launches of thirty calls with one launch of three hundred.
Repeated calls share runtime state. Java-specific compilation behavior
needs separate evidence on the actual runner.

### 5. Producing wrong data without doing anything obviously wrong!

[Paper](https://doi.org/10.1145/1508244.1508275) · **4/5.** Vary environment
padding and link order independently for the same native search workload.
Report how often the winner changes across layouts. These perturbations
sample only a few of the layouts a deployment can produce.

### 6. STABILIZER: Statistically Sound Performance Evaluation

[Paper](https://www.cs.umass.edu/~emery/pubs/stabilizer-asplos13.pdf) · **3/5.**
Try randomized placement of generated C functions across builds. Compare
timing dispersion with repeated launches of one binary. Static permutations
cover code placement only. They miss the paper's runtime randomization.

### 7. Virtual machine warmup blows hot and cold

[Paper](https://doi.org/10.1145/3133876) · **5/5.** Retain the five discarded
calls in a diagnostic run. Plot ordered times for several hundred calls per
launch and compare early and late windows. Flag continuing drift. A flat
window in one workload cannot justify a universal warmup count.

### 8. Validity of the single processor approach to achieving large scale computing capabilities

[Paper](https://doi.org/10.1145/1465482.1465560) · **4/5.** Apply Amdahl's
bound to a [profile](profiling.md): if solving takes fraction `f` of elapsed
time, halving it predicts a total time fraction of `1 - f/2`. Compare with
a timed workflow. Nested stages overlap, and a cache change can also alter
encoding work.

## Energy measurement

### 9. Measuring energy consumption for short code paths using RAPL

[Paper](https://doi.org/10.1145/2425248.2425252) · **4/5.** Double the
number of searches per batch until package energy deltas exceed the counter
step and joules per search stabilize. Measure an empty batch too. Report
unavailable counters explicitly. Package readings include competing work.

### 10. RAPL in Action: Experiences in Using RAPL for Power Measurements

[Paper](https://doi.org/10.1145/3177754) · **4/5.** Record the processor,
counter domain, range and elapsed time with each proof batch. Replay
synthetic readings across a wrap and compare with a known delta. Two
endpoints cannot disambiguate multiple wraps without a power bound.

### 11. Measuring Energy and Power with PAPI

[Paper](https://web.eece.maine.edu/~vweaver/papers/pasa2012/pasa2012_power.pdf) · **3/5.**
Compare PAPI and direct Linux energy readings around identical JSON batches.
Measure read overhead and verify units first. Two interfaces to the same
sensor can agree even when the sensor is inaccurate.

### 12. A Validation of DRAM RAPL Power Measurements

[Paper](https://doi.org/10.1145/2989081.2989088) · **3/5.** Vary the JSON
working set across cache capacity. Record memory energy separately where
available and compare with an instrumented memory supply. Package totals
alone cannot isolate the cost of memory traffic.

### 13. Power measurement techniques on standard compute nodes: A quantitative comparison

[Paper](https://doi.org/10.1109/ISPASS.2013.6557170) · **3/5.** Synchronize
wall meter readings with long runs of cold proofs. Compare the ranking of
two builds at the wall and at the CPU package. Fans and power conversion
contribute to only one of those measurements.

### 14. A Comparative Study of Methods for Measurement of Energy of Computing

[Paper](https://doi.org/10.3390/en12112204) · **3/5.** Integrate sampled
power over a compiler and solver run, then downsample the trace at several
offsets. Measure how much the estimated joules change. The highest available
sample rate can still miss short peaks.

### 15. Energy efficiency across programming languages: how do energy, time, and memory relate?

[Paper](https://doi.org/10.1145/3136014.3136031) · **4/5.** Compare native
and interpreted runs of the same checked workload on elapsed time, joules
per correct answer and peak memory. Separate compilation cost. Results on
one host describe these implementations and inputs only.

## Verification

### 16. Invariant Diffs

[Paper](https://arxiv.org/abs/1911.07988) · **4/5.** At matched branches
before and after a [body edit](verified-changes.md), ask Z3 for an input
that changes branch reachability. Test a boundary shift and an equivalent
rewrite. A different path can still return the same answer.

### 17. Validating the eBPF Verifier via State Embedding

[Paper](https://www.usenix.org/conference/osdi24/presentation/sun-hao) · **5/5.**
For every admitted byte in a small function, record the interpreter's
branch and local value. Assert that state in the symbolic path query.
An unsatisfiable answer exposes disagreement. This checks reachable
samples only and will miss extra states the encoder admits.

### 18. Specification and verification in the field: Applying formal methods to BPF just-in-time compilers in the Linux kernel

[Paper](https://www.usenix.org/conference/osdi20/presentation/nelson) · **4/5.**
Specify a single lowering rule for unsigned division. Compare emitted code
with an independent integer oracle at zero, one and width boundaries.
Check the failure path separately. A rule test leaves composition and the
host compiler unchecked.

### 19. Gauntlet: Finding Bugs in Compilers for Programmable Packet Processing

[Paper](https://www.usenix.org/conference/osdi20/presentation/ruffy) · **5/5.**
Generate short expressions that combine width conversions and comparisons.
Use independent expected values in the [target tests](../tests/unified.rs).
Count how often a deliberately misplaced truncation escapes. Restrict the
generator to operations with defined source semantics.

### 20. DuoAI: Fast, Automated Inference of Inductive Invariants for Verifying Distributed Protocols

[Paper](https://www.usenix.org/conference/osdi22/presentation/yao) · **3/5.**
Enumerate candidate relations between pending and published request IDs in
the [search controller](../examples/browser-search/). Check initialization
and preservation for each event. A small template set may omit the
relation needed to rule out stale results.

### 21. Push-Button Verification of File Systems via Crash Refinement

[Paper](https://www.usenix.org/conference/osdi16/technical-sessions/presentation/sigurbjarnarson) · **4/5.**
Interrupt the [journal](durable-storage.md) at each sync and rename. Check
recovery against allowed prefixes of an independent transaction log.
Killing a process leaves kernel caches intact, so test power loss separately.

### 22. Automated Verification of Idempotence for Stateful Serverless Applications

[Paper](https://www.usenix.org/conference/osdi23/presentation/ding) · **5/5.**
Retry a transfer after each possible lost acknowledgement. Compare balances
and recorded outcomes with one execution. Change the amount on a reused
request ID and require rejection. This model excludes external side effects.

## Agent usability

Use fresh sessions and matched tasks under a fixed token budget. Keep
contracts and hidden tests outside the editable files. Record proof failures
and timeouts separately. Use new tasks alongside the [frozen trials](agent-trials.md).

### 23. Evaluating Large Language Models Trained on Code

[Paper](https://arxiv.org/abs/2107.03374) · **5/5.** Report first-attempt
success and the chance that at least one of five fresh proposals passes
all checks. Charge all five proposals to the budget. Revisions that see
prior diagnostics belong in a separate series.

### 24. Is Your Code Generated by ChatGPT Really Correct? Rigorous Evaluation of Large Language Models for Code Generation

[Paper](https://arxiv.org/abs/2305.01210) · **5/5.** Expand hidden tests
around byte boundaries and empty inputs. Count passing submissions that
the extra cases overturn. Derive answers independently because generated
tests can repeat the implementation's mistake.

### 25. SWE-bench: Can Language Models Resolve Real-World GitHub Issues?

[Paper](https://arxiv.org/abs/2310.06770) · **4/5.** Recreate a historical
gilt change at its parent revision. Require both the new regression and
previously passing tests to succeed. Public fixes may appear in training
data, so include unpublished variants.

### 26. CRUXEval: A Benchmark for Code Reasoning, Understanding and Execution

[Paper](https://arxiv.org/abs/2401.03065) · **5/5.** Ask agents to predict
a guard's result and separately supply an input that reaches its false
branch. Grade with the interpreter. Exclude unreachable branches unless
the task explicitly accepts an impossibility proof.

### 27. Self-Refine: Iterative Refinement with Self-Feedback

[Paper](https://arxiv.org/abs/2303.17651) · **4/5.** Give one group a
self-critique turn before revision and another the same token allowance
for direct editing. Compare protected repairs. Extra model calls can raise
latency even with equal token budgets.

### 28. Reflexion: Language Agents with Verbal Reinforcement Learning

[Paper](https://arxiv.org/abs/2303.11366) · **4/5.** Carry one short
description of a prior mistake into a related task. Count repeated
signedness errors against fresh sessions. Remove concrete answers because
near-duplicate tasks can reward copying.

### 29. LEVER: Learning to Verify Language-to-Code Generation with Execution

[Paper](https://arxiv.org/abs/2302.08468) · **4/5.** Rank five candidates
by their public execution results before spending one proof attempt.
Compare with submission order. A ranking heuristic can miss a valid
candidate and never substitutes for the proof.

### 30. LeanDojo: Theorem Proving with Retrieval-Augmented Language Models

[Paper](https://arxiv.org/abs/2306.15626) · **4/5.** Restrict suggestions to
helpers visible at the edit site. Measure unresolved names and successful
proofs on tasks whose required helper never appeared in the examples.
Visibility alone says little about whether a contract is useful.

## Tail recursion

The [call graph check](../src/engine.rs#L238-L252) rejects recursion and
depths above 64. Use isolated prototypes first. A bounded stack and a
termination argument answer different questions.

### 31. Proper tail recursion and space efficiency

[Paper](https://doi.org/10.1145/277652.277719) · **2/5.** Lower a direct
tail call to a loop with simultaneous argument updates. Swap two arguments
on each step and compare with an iterative oracle under a small stack
limit. This covers neither mutual calls nor general Scheme semantics.

### 32. The size-change principle for program termination

[Paper](https://doi.org/10.1145/360204.360210) · **4/5.** Prototype a
decrease check on a proposed unsigned countdown. Require the recursive
edge to imply a strict decrease. Reject an unchanged argument and a
decrement at zero. This narrow rule misses decreases across several calls.

### 33. Tail recursion without space leaks

[Paper](https://doi.org/10.1017/S0956796800000277) · **2/5.** Measure live
interpreter environments during a million countdown steps. Reject a loop
that retains every old frame despite constant native stack depth. The
paper studies lazy evaluation, so its retention mechanisms may differ.

### 34. Continuation-Passing C, compiling threads to events through continuations

[Paper](https://doi.org/10.1007/s10990-012-9084-5) · **2/5.** Compare a
dispatcher for two mutually recursive states with a hand-written C loop.
Measure allocations and time per transition. Event scheduling adds little
to a direct self-call and would confound this comparison.

### 35. Tail Modulo Cons

[Paper](https://arxiv.org/abs/2102.09823) · **1/5.** If gilt gains recursive
lists, compare destination passing with a map that builds a reversed list
and then restores the order.
Check order and allocation counts on long lists. The transformation needs
constructor positions that scalar countdowns lack.

### 36. Tail Modulo Cons, OCaml, and Relational Separation Logic

[Paper](https://doi.org/10.1145/3704915) · **1/5.** For a future list
builder, relate the direct result to the destination after each write.
Deliberately alias two output slots and require the proof to fail. This
needs a model of heap ownership beyond scalar equality.

## Search performance

The [native search](../src/runtime.c#L349-L392) filters candidate starts by
the first and last bytes. It delegates long needles to `memmem`. Check
first-match offsets against a scalar scan, including misses, empty needles
and nonzero start offsets. Time preprocessing separately.

### 37. Fast Pattern Matching in Strings

[Paper](https://doi.org/10.1137/0206024) · **4/5.** Compare a prefix table
with the current filter on repeated prefixes that fail near the middle.
Count bytes compared per input byte. Table construction can dominate a
single short line.

### 38. A fast string searching algorithm

[Paper](https://doi.org/10.1145/359842.359859) · **4/5.** Reuse Boyer-Moore
skip tables across lines for one fixed literal. Sweep lengths around 32
and report early hits separately. Small alphabets can leave little room
to skip.

### 39. Two-way string-matching

[Paper](https://doi.org/10.1145/116825.116845) · **5/5.** Benchmark a
two-way matcher on periodic needles of lengths 31, 32 and 33. Compare
with both the current dispatch and a direct libc call. Check the libc
version because it may already implement the same algorithm.

### 40. A very fast substring search algorithm

[Paper](https://doi.org/10.1145/79173.79184) · **4/5.** Try a skip table
indexed by the byte after the current window. Put the final window against
a guard page and test a final-byte mismatch. No lookahead byte exists
there, so the last comparison needs its own path.

### 41. Efficient string matching: an aid to bibliographic search

[Paper](https://doi.org/10.1145/360825.360855) · **3/5.** Compare one
Aho-Corasick scan with repeated `find` calls for 2, 8 and 32 literals.
Include overlapping matches and specify tie order. A multi-pattern search
needs a caller that can supply the patterns together.

### 42. Hyperscan: A Fast Multi-pattern Regex Matcher for Modern CPUs

[Paper](https://www.usenix.org/conference/nsdi19/presentation/wang-xiang) · **3/5.**
Use mandatory literals to prefilter a fixed set of regular expressions.
Count skipped regex calls and check all matches against an unfiltered run.
Alternatives without a common literal must bypass the filter.

### 43. Broadword Implementation of Rank/Select Queries

[Paper](https://doi.org/10.1007/978-3-540-68552-4_12) · **3/5.** Store
matching line numbers in a bitmap. Compare selecting the hundredth match
with rescanning the file and indexing a list of offsets. Include the cost
of building the bitmap. A caller that stops at the first hit gains nothing.

### 44. Array Layouts for Comparison-Based Searching

[Paper](https://arxiv.org/abs/1509.05053) · **3/5.** Compare sorted and
breadth-first layouts for lookup in a frozen table of symbol offsets.
Include construction cost and misses. Frequent edits can erase any gain,
and the result says nothing about substring scans.

## JSON performance

The [reader](../src/json.c#L35-L184) hashes decoded strings, checks UTF-8
and has a decimal fast path. Compare complete token streams with independent
expected results before timing. Report input bytes per second separately
for in-memory parsing and file loading.

### 45. Parsing Gigabytes of JSON per Second

[Paper](https://arxiv.org/abs/1902.08318) · **4/5.** Prototype a block scan
for punctuation outside strings before token decoding. Split runs of
backslashes at every block boundary. Measure extra index bytes because
the second pass can cost more than it saves on small documents.

### 46. On-Demand JSON: A Better Way to Parse Documents?

[Paper](https://arxiv.org/abs/2312.17149) · **4/5.** Defer string hashing
until a consumer requests it. Compare a token counter and a consumer that
reads every hash. Keep validation eager and reject malformed unused fields.
Consumers that read all values may pay extra dispatch costs.

### 47. Mison: A Fast JSON Parser for Data Analytics

[Paper](https://www.vldb.org/pvldb/vol10/p1118-li.pdf) · **3/5.** Predict
the position of a requested field across repeated records. Verify the key
and fall back on mismatch. Shuffle keys and include duplicates. A position
hint alone cannot establish which occurrence the caller expects.

### 48. Validating UTF-8 In Less Than One Instruction Per Byte

[Paper](https://arxiv.org/abs/2010.03090) · **4/5.** Compare block validation
with the current per-string checks on multilingual text. Split invalid
sequences across blocks and check rejection. Valid UTF-8 input can still
contain an invalid escaped surrogate, so retain escape checks.

### 49. Number Parsing at a Gigabyte per Second

[Paper](https://arxiv.org/abs/2101.11408) · **5/5.** Count calls to
`strtod` by exponent and digit length. Try a fast conversion for common
exponents and compare binary64 bits with a high-precision rounding oracle.
Include negative zero and halfway values. Keep a fallback for ambiguous
rounding and enforce gilt's finite-number rule.

### 50. Fast number parsing without fallback

[Paper](https://doi.org/10.1002/spe.3198) · **4/5.** Instrument a candidate
decimal converter to count ambiguous products for inputs with at most
19 significant digits. Compare with exact rational rounding at the smallest
normal value and near overflow. A result for bounded significands cannot
justify dropping the long-input path.
