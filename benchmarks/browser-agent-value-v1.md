# Browser agent value — prospective comparison (frozen with the run manifest)

## Question and claim boundary

Can an agent obtain universal source-contract checks for browser state-maintenance
changes at a modest incremental cost over ordinary TypeScript with credible tests?
This is an assistant-authored controlled pilot, not independent effectiveness or
total lifecycle-cost evidence. No result is presumed positive. Existing scalar
benchmark gates are not changed by this protocol.

Evaluate four maintenance changes: coalesce refresh requests, finish a refresh with
a queued restart, retry a current failed request under a bounded budget, and clamp
selection after a pagination resize. These are single-module state transitions
used in browser scheduling; they are not complete frontend applications. Preserve
an explicit unsupported anchor: merging/deduplicating streamed result collections
by stable identity. The current verified dialect cannot represent that workload.

## Arms and information

1. Ordinary TypeScript: strict type checking, runtime input/output domain checks,
   and public boundary/property cases. Native bigint matches the verified ABI.
2. Verified `.vts`: the same behavioral cases plus full-program proof against
   protected contracts, then actual emitted JavaScript execution.

Both receive identical requirements, input/output types, seed behavior and visible
cases. The TypeScript prompt also receives the canonical guarantee as documentation
so the verified arm does not gain exclusive requirement information. Both may edit
one function body, under the existing interface. TypeScript may use ordinary local
statements; `.vts` uses its documented bounded object-expression syntax. The latter's
extra language onboarding is included in its prompt and usage, not silently free.
Controller/tooling code and contracts are frozen, not editable by trial proposals.
Contracts state relational/frame guarantees rather than exposing the reference's
field-by-field executable expressions. The first preflight in
`evidence/browser-agent-value-v1/` used the latter and was superseded before any
model requests. Its artifacts remain; this correction changes no outcome threshold.

Source proofs and finite tests are different assurance classes. The TS arm does not
fail merely because it lacks a universal proof. Hidden behavioral success, public
acceptance and proof success are reported separately. Runtime/library and compiler
trust boundaries remain explicit for both arms.

## Procedure

Validate reference implementations, independently expressed behavioral oracles,
boundary-sensitive mutants and gate failures before freezing sources. Public cases
must include zero/MAX epochs, stale/current tickets, active/inactive states, retry
limits and empty/single-item pagination; hiding obvious boundary cases to make the
proof checker win is prohibited. Hidden cases add deterministic independent random
inputs and cross-field combinations. All candidate execution runs sandboxed with
no access to hidden expectations or the model transport.

Two repetitions × four tasks × two arms = 16 trials. Rotate arm order by task and
repetition. Use fresh tool-denied `openai/gpt-6-astra#medium` sessions, with at most
three proposals per trial and 120 seconds per request. Feed public checker feedback
and prior proposals back to the next fresh request. Hidden cases grade final code
only and never enter feedback. No retries replacing bad model responses or unknown
usage. Preserve failed trials, partial attempts and transport errors.

No model requests until the protocol, source snapshots, tool versions, schedule,
public/hidden corpora and preflight results are frozen. Development failures remain
separate evidence, never silently replaced in the frozen run.

## Prospective decision criteria

Report a narrow **incremental assurance-at-comparable-agent-cost** result only if:

- Verified-arm final hidden correctness is no worse than TS, with at least 7/8
  successful trials in each arm, and every verified success has an actual proof.
- The verified arm uses at most 1.25× TS's total input tokens and at most 1.25× its
  total output tokens across all scheduled trials, including failed attempts.
- Its median total trial latency is at most 2× TS's, and no correctness regression
  is concealed by contract weakening, missing usage or unsupported scope.
- Both gates detect the declared ordinary defect controls; any additional proof
  detection is reported separately, not manufactured by withholding obvious tests.

These tolerances operationalize a bounded premium for added assurance; they are not
a billing formula or statistical population estimate. Also report all paired task
ratios, proposals, pass rates, reasoning/cache components, model/checker/controller
times, emitted behavior and failures. A ceiling effect means repair effectiveness
remains unmeasured, not that one arm repairs better.

Record fixture/spec/test/harness setup timing prospectively from the preparation
ledger's start. Earlier compiler development, this protocol's initial design and
tool installation before that timestamp are unmeasured sunk effort, not zero.
Elapsed setup time is not human labor time or agent token usage. Report it separately
and do not assert total-cost parity or amortization without those missing inputs.

If gates fail, publish the exact failure and decide whether there is an actionable
workflow obstacle or insufficient evidence. Do not adjust thresholds or launch a
replacement benchmark merely to obtain a positive outcome.
