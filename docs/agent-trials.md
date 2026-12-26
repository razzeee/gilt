# Actual bounded proposal-agent trials

`scripts/agent_trials.py` used the stateless OpenCode generation endpoint with
`openai/gpt-6-astra`, variant `medium`. Models received source, contracts, and
controller-supplied feedback, with no tools or filesystem access. The host retained
the protected baseline and final grader. Only one function-body expression could
be proposed per attempt. All final candidates underwent modular verification.

Three seeded repair tasks were each run twice under example-only feedback and
proof feedback, with alternating condition order, a maximum of three proposals,
and a 90-second request timeout. Both modes repaired **6/6 trials on their first
proposal**. Neither produced a false visible acceptance. Thus these trials show
**no measured proposal-count or success-rate advantage for proof feedback**.

Total model transport times were 17.24 s (examples) and 17.48 s (proof).
Feedback evaluation totals were 17.54 ms and 1,351.58 ms respectively. These are
small-sample observations, not general productivity claims. Tokens, cost, and
sampling seeds are unavailable through this endpoint and recorded as null.

Exact prompts, responses, candidate sources, hidden grades and timings are retained
in `evidence/agent-trials/`. This is a real model-plus-feedback experiment on a
synthetic corpus, not a trial of full autonomous coding tools. Larger, harder and
independent tasks are needed to assess productivity improvements.

## Measured transport follow-up

The original stateless evidence remains unchanged. A new session-based transport
(`scripts/model_transport.py`) uses fresh one-step, tool-denied sessions and reads
token components from the assistant message. It fails on missing usage, extra
steps, tool use, wrong models or unfinished responses. Saved artifacts exclude
reasoning text and opaque provider state. Reported zero cost is not treated as
evidence of zero billing.

The measured full-report rerun (`evidence/agent-trials-measured/`) again achieved
6/6 first-proposal repairs in both arms:

| Reported component | Examples | Proof |
| --- | ---: | ---: |
| Input | 12,262 | 17,464 |
| Output | 177 | 176 |
| Reasoning | 73 | 71 |
| Cache read/write | 0 / 0 | 0 / 0 |

Proof feedback used **42.4% more input tokens**, largely carrying full proof-report
metadata. Components are kept separate rather than assuming their overlap
semantics. This is a new experiment with common session/system overhead, not
reconstructed token use for the earlier stateless calls. No repair advantage was
demonstrated. The protocol is `benchmarks/measured-pilot-protocol.md`.

The open broader comparison against Rust plus tests and Verus/Creusot is specified
in `benchmarks/comparative-evaluation-protocol.md`, including support coverage,
hidden success, consumption, latency, uncertainty and setup-effort thresholds.
It has not run. The bounded engineering work does not establish the original
productivity or feature-completeness claim.

## Compact feedback result

The separately preregistered compact-report pilot removed provenance metadata and
successful obligations from model prompts while retaining all diagnostics,
counterexamples and unsuccessful-function statuses. Complete host reports remain
saved. `evidence/agent-trials-compact/` contains another 12 actual trials; again,
every repair passed on the first proposal.

| Reported component | Compact examples | Compact proof |
| --- | ---: | ---: |
| Input | 12,136 | 13,154 |
| Output | 176 | 176 |
| Reasoning | 67 | 72 |
| Cache read/write | 0 / 0 | 0 / 0 |

Compact proof feedback used **24.7% fewer input tokens** than full proof reports,
meeting the recorded engineering target without an observed repair regression.
It still used **8.4% more input tokens** than compact example feedback. This is a
small sequential formatting comparison, not evidence that proof feedback improves
general productivity. No latency or reasoning-token advantage is established.

Both measured runs passed `scripts/audit_agent_trials.py`, which checks retained
prompt/response/candidate hashes, final grades and recomputed token-component
totals. The protocols and original outcomes remain available for inspection.
