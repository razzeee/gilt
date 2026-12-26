# Investment decision: test assurance at comparable cost

## Decision now

**Browser update:** the [prospective checked-binding follow-up](browser-agent-value-followup-results.md)
passed its retained assurance-at-comparable-agent-cost gates: 8/8 successes per arm,
verified input +8.34%, output +2.28%, and essentially equal median time. This justifies
an owner-selected browser-state integration, alongside the separate Aileron Verus
work. It does not establish whole-project productivity or total-cost parity. The
initial browser pilot's failed output gate remains recorded.

**Current recommendation: pursue a Rust/Verus-based agent workflow.** The
[final broader benchmark](broad-proof-results.md) passed all 12 trials, including
contract authoring checked against protected intended guarantees. All three extra
attempts repaired specification type mismatches. Close the exploratory benchmark
phase; prioritize contract authoring and diagnostics in a useful integration slice.
General cost parity, independent effectiveness and owner adoption remain unproved.

The following paragraphs preserve the earlier evidence and intermediate decisions.

Latest stateful [routing pilot](assurance-routing-results.md): all 16 trials passed,
but interface-only Verus context saved only 12.4% input versus full Verus and still
used 1.91× input versus interface-only Rust. Context trimming alone missed the
frozen gates. Investigate checked proof assistance on new tasks before broad
expansion; this pilot does not rank unsupported gilt against Verus.

Revised after discussion: pursue [assurance at comparable cost](assurance-at-parity.md),
including a compact Rust/Verus workflow. The completed
[compact-proof screen](compact-proof-results.md) failed its input-saving gates,
but gilt's 3% input overhead versus Rust does not rule out worthwhile added
assurance. Rust tests did not establish the proof arms' universal contracts.
The browser candidate remains an option rather than the immediate next investment.

**Keep broad expansion conditional on evidence.** Investigate the narrower
assurance proposition and whether reusing Rust/Verus provides it more cheaply.
The existing subset does not yet establish application coverage or justify the
full maintenance cost of a separate language, compiler, runtime and ecosystem.

**A narrowly scoped Verus workflow may be worthwhile for high-cost invariants.**
That is an assurance proposition, not a demonstrated speed or token-saving
proposition. Before further infrastructure work, identify an actual application
owner and a costly requirement they want protected. If nobody needs the guarantee
enough to tolerate its cost, stop this line of product development.

This is a resource-allocation recommendation under limited evidence, not a claim
that an unrun controlled study has disproved the broader idea.

## Evidence behind the decision

The audited application calibration achieved 8/8 successes for both Rust and
Verus. Rust needed eight proposals, Verus ten. Verus used 134,619 input tokens
versus 47,152 (about 2.85×), and median controller latency was 26.70 versus
10.14 seconds (about 2.63×). Output and reasoning components are reported
separately in [the results](application-calibration-results.md); input tokens are
not a validated combined billing/productivity metric.

The added Verus attempts repaired missing loop invariants. They did not uncover
a demonstrated behavioral bug that the Rust arm accepted. The earlier common
four-task calibration also used eight Rust proposals versus ten each for
gilt and Verus. Repeated first-proposal successes reveal a ceiling in the
existing task sets. They cannot establish the value of proof-guided repair.

gilt supported four of six small calibration tasks and none of the four
application tasks. A Rust/Python host around a verified kernel does not remedy
that coverage gap. The 30-task effectiveness study's original thresholds remain
unchanged and unfulfilled; do not pool these small pilots to manufacture that
study. [The critical review](investment-evidence-review.md) cites the primary
trial, preflight and protocol records and records the authorship confounding.

What is genuinely demonstrated is source-level checking of declared properties
such as conservation, reservation capacity and chain rollback, plus a change gate
that protects those contracts. Those guarantees extend beyond the sampled test
inputs under the stated verifier/toolchain assumptions. They are potentially
valuable even if generating the code costs more. Neither proof success nor the
number of seeded defects rejected quantifies avoided real-world losses.

## Scaling experiment: the durable wrapper is a correctness prototype

A new fixed-size probe ran three samples at 0, 16, 64 and 256 prior ordinary
transfer batches for each native engine. Sources, settings, raw samples and
compiler reports are in `evidence/application-store-scaling-v1/`; reproduce with
`scripts/benchmark_application_store.py` using a new output directory.

At 256 batches, median recovery was about 81–84 ms, a new submission 31–32 ms,
and an exact retry on an already-open handle 0.21 ms. At 64 batches, recovery was
about 10 ms and submission about 3.4–3.5 ms. The journal grew from 60,282 bytes at
64 batches to 671,575 bytes at 256 batches. Every sampled operation was checked
against a direct expected-state formula rather than the implementation's replay;
this check is still assistant-authored.

These are warm-cache measurements on **tmpfs (RAM-backed storage)** on this local
machine with default compiler settings, fixed arm order and only two accounts.
They do not include physical-disk flush latency. They are not throughput claims,
confidence intervals or language-performance rankings. A retry after reopening
also pays recovery cost; the 0.21 ms number excludes it.

The cause is visible in `scripts/application_store.py`: every record repeats the
complete growing history, and each new submission replays the complete journal.
For this workload, retained snapshot volume grows quadratically with transfers.
The native replay scan and output also grow with history. Production deployment
would require a new persistence/performance design and renewed crash/retry
validation. Optimizing that now would not answer the language-investment question.

## The next experiment, and when to stop

Spend the next evaluation budget on **one real, externally selected change**, not
another language feature or synthetic transfer repair:

1. An application owner supplies a historical bug or upcoming change, its impact,
   and the guarantee they want. A reviewer outside this authoring system freezes
   requirements and adversarial acceptance cases before proposals are generated.
2. Choose a change needing specification work, not just restoration of a supplied
   body. It should include an interaction with retries or another state transition.
   Run Rust with a credible test/property-test workflow and Verus with equivalent
   behavioral tests. Record unsupported properties explicitly.
3. Freeze three fresh trials per supported arm, five proposals maximum, 120 seconds
   per proposal and ten minutes per trial, following the existing transport and
   sandbox rules. Record all failures. Measure task/specification/test setup and
   reviewer help separately rather than treating fixtures as free. No trials have
   been launched under this proposed follow-up.
4. Before execution, the owner states acceptable setup, maintenance and latency
   costs for that guarantee. Evaluate those costs alongside hidden behavioral
   success, exact proved properties and the remaining trusted boundary.
5. Stop if the spec cannot credibly capture the costly failure, the owner does not
   value the guarantee, or verification exceeds the owner's predeclared cost
   budget. A favorable result licenses a broader study, not a general productivity
   claim. Keep the original 30-task success criteria intact.

The assurance break-even question is whether amortized specification/proof
maintenance and workflow costs are less than the value of reduced escaped-defect
risk and audit work. The present experiments estimate neither that risk reduction
nor the customer's value, so they cannot supply an ROI number.

Only revisit a new language if this real workflow exposes a recurring,
high-cost obstacle that a small Verus integration cannot remove. Then compare a
minimal frontend addressing that obstacle directly against Verus, including
migration and setup costs. Syntax preference alone is insufficient.

**Current missing input:** a real owner-selected change and an outside reviewer.
Another same-system agent can critique records, but is not independent task
authorship. Until those inputs exist, the evidence favors stopping broad language
expansion and retaining the verified-kernel work as an optional assurance tool.
