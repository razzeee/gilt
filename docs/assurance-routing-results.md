# Stateful routing benchmark: context trimming is insufficient

## Decision

The interface-context prototype preserves verification but misses its frozen
investment gates. Do not expand this particular context-only approach as if it
delivered assurance at Rust-like cost. The next mechanism worth testing is checked
proof assistance over Rust/Verus, especially loop snapshot/frame invariants.
This does not establish that a separate language is inferior: gilt cannot
express these two collection/state tasks and has no measured trial cells here.

## Audited results

All 16 scheduled trials passed, with complete usage from 20 fresh response
sessions. Each condition has four trials (two tasks, two repetitions):

- Rust/full: 85,748 input; 1,413 output; 59 reasoning; four proposals; median 9.76 s.
- Rust/interface: 80,268 input; 1,391 output; 53 reasoning; four proposals; median 11.00 s.
- Verus/full: 175,093 input; 3,856 output; 96 reasoning; six proposals; median 33.33 s.
- Verus/interface: 153,443 input; 3,623 output; 100 reasoning; six proposals; median 37.53 s.

Cache components were zero. These are separate usage components, not billing
totals. Compared with full Verus, interface context saved 12.4% input and 6.0%
output, but its observed median latency increased 12.6%. The required input saving
was 20% and permitted latency regression 10%; both gates failed. Four observations
per condition are insufficient to infer a stable latency regression generally.

Against Rust/interface, Verus/interface used 1.91× input, 2.60× output and 3.41×
median controller time. It passed behavioral parity but missed all three <=1.10×
cost/latency gates. This quantifies the additional effort for source proofs here;
Rust's finite tests are not equivalent universal assurance.

Input savings from interface context were 11.3% on reservation accounting and
12.9% on iterative chains for Verus, versus 5.5% and 7.3% for Rust. The generic
context benefit exists in both arms. Two reused, assistant-authored task groups
cannot support a population confidence interval or an independent effectiveness
claim. Stronger claims require new externally reviewed tasks.

## What explains the extra work

Both repetitions in both Verus conditions required a second proposal on iterative
chains. Inspection of retained attempts identifies the same missing equality
between a ghost snapshot and the input-state model as a loop invariant. The second
repetition repairs in both conditions add only that invariant. Full-program proof
acceptance confirms its sufficiency for those candidates; this is not evidence
that an executable behavioral defect escaped Rust's tests.

Context removal left the contracts and spec definitions visible but did not remove
the proof obligation. The experiment therefore suggests a more specific next
test than further source elision: generate or suggest sound frame/snapshot facts,
and require Verus to prove them. Do not solve the recorded benchmark by hardcoding
this equality and present that as a fresh effectiveness result.

## Recommended next benchmark

Compare direct Verus, context-only Verus and a checked proof-assistance prototype
on **new** loop/refactor changes, with a matched Rust behavioral baseline. Include
cases where a snapshot equality is valid and where a state update makes it invalid;
incorrect generated facts must fail verification. Preserve all existing contracts
and assumptions. Cover more than the observed missing invariant, and include
contract authoring/maintenance rather than only protected-body edits.

Log implementation/setup and maintenance effort prospectively before creating the
new prototype. Separate its automatic verifier retries from model retries and
include both in latency. Freeze references, mutations and decision criteria before
model trials. Use prior tasks only as development smoke checks. This is an
engineering recommendation to test Rust reuse, not proof that the route will win.

## Evidence and limitations

- Protocol: `benchmarks/assurance-routing-v1/PROTOCOL.md`, frozen with source hashes.
- Full preflight: `evidence/assurance-routing-v1/preflight/`, including reference,
  repair-seed and composed-change checks for the underlying application suite.
- Trial corpus: 252 public and 1,040 hidden snapshots; no exact trace overlap.
- Audit: `python3 scripts/audit_assurance_routing.py evidence/assurance-routing-v1 --write`
  reconstructs frozen prompts, complete candidate sources, grades and usage;
  `audit.json` reports `complete: true` and the individual gates.
- Audit tests reject altered prompts, usage, public corpus, duplicated preflight
  cells and disabled assertions. The complete Python suite passed 60 tests before
  final reporting; `git diff --check` passed.
- Timing breakdowns in the audit distinguish model time, proposal compile/proof
  and execution. Controller time also includes initial/hidden grading. No native
  runtime speed advantage or compiler-correctness theorem is inferred.
- Setup authoring effort was not metered; historical effort is explicitly unknown.
  This marginal trial cannot establish amortized total-cost parity. No automatic
  proof generation, new-contract authoring or browser implementation was tested.

The original scalar gilt results remain separate: near Rust's token usage
with stronger source assurance in a much smaller subset. Application support and
proof automation are the outstanding tradeoffs, not a settled language ranking.
