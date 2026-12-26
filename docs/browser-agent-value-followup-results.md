# Positive bounded result: stronger source assurance at comparable agent cost

**For the tested supplied-contract browser state transitions, the verified workflow
adds universal source-contract checking at a small measured agent-token premium.**
This is the first positive prospective result for this browser direction. It is not
a theorem about agent productivity or proof of whole-application/lifecycle value.

## Frozen follow-up results

| Metric | Strict TypeScript + credible tests | Verified dialect + same tests |
|---|---:|---:|
| Hidden-correct trials | 8/8 | 8/8 |
| Proposals | 8 | 8 |
| Input tokens | 17,196 | 18,630 |
| Output tokens | 702 | 718 |
| Reasoning tokens | 92 | 97 |
| Median total trial time | 5.654 s | 5.663 s |
| Source-contract proof for successful proposals | No | Yes, 8/8 |

All 16 sessions are fresh and have complete usage; cache components are zero.
Verified/TS ratios are **1.08339 input**, **1.02279 output**, and **1.00166 median
time**. Every frozen gate passes: correctness no worse, at least 7/8 successes per
arm, no more than 25% extra input or output separately, and at most 2× median time.
The tiny timing difference is not evidence of a stable performance advantage.

The new tasks were optimistic save acknowledgments, ordered page completion,
closed-session request budgets and inclusive idle timeouts with clock rollback.
Both arms received the same requirements, relational guarantees and public boundary
tests. Hidden grading never entered feedback. TS retained strict typing and ordinary
local statements; the verified dialect documented its restricted syntax explicitly.

## Why this is useful for agent work

The successful verified proposals are familiar `const` bindings, boolean conditions
and record returns. The agent supplied **no proof scripts, loop invariants or manual
solver facts**. The compiler proved the protected relational contracts for all
admitted inputs, including full-width arithmetic and stale/closed-state cases.

An agent can therefore edit this class of transition code while an automated gate
enforces the supplied guarantee over the entire modeled input domain. In this trial,
that added source assurance cost 1,434 extra input tokens and 16 extra output tokens
across eight changes. Those are measured components, not a billing total. Finite
tests remain useful in both arms, especially at the JavaScript boundary.

Both arms passed immediately and both public gates caught every declared ordinary
defect control. The experiment therefore **does not demonstrate better repair,
fewer observed escaped bugs, or more successful tasks**. Its positive result is
stronger source assurance at comparable marginal proposal cost.

## The failed pilot remains failed

The [original browser pilot](browser-agent-value-results.md) used 37.8% more output
tokens and failed its 25% output gate. Inspection showed that TypeScript shared
conditions through locals while the verified syntax forced repetition. Added
[checked scalar bindings](checked-browser-bindings.md), then verified all four
existing TS drain/retry bodies unchanged. Eight wrong/unsafe-local controls failed.

This follow-up used new, previously untrialed tasks and retained the original
thresholds. The workloads differ, so the output-premium change from 37.8% to 2.3%
is **not a controlled causal estimate of the feature's effect**. The unchanged-code
replay establishes technical support for the concise form; the fresh follow-up
establishes the new bounded cost observation. Neither rewrites the initial failure.

## Audit and reproducibility

- Protocol: `benchmarks/browser-agent-value-followup-v1.md` plus the retained
  original procedure/thresholds in `benchmarks/browser-agent-value-v1.md`.
- Frozen inputs, tools, corpora, references, prompts and responses:
  `evidence/browser-agent-followup-v1/`.
- `audit.json`: passed; all 16 final candidates independently recompiled and rerun
  from retained bodies. Source and protected-baseline hashes in emitted artifacts
  match. All prompt histories, session identities, grade outputs and usage match.
- The auditor's source is retained under `auditors/<sha256>.py`. Reconstruct with
  `python3 scripts/audit_browser_value.py evidence/browser-agent-followup-v1
  --runner browser_followup_trials`. Existing recheck artifacts are validated;
  `--recheck` intentionally refuses to overwrite them.
- I inspected all 16 final bodies for purity/scope. They use only local scalar
  bindings, conditions and record construction, and preserve the intended state.
- Both arms passed all references and rejected 12 ordinary defect controls each:
  32 preflight cells. Verified rejections include actual proof counterexamples.
- Compiler regression/safety suite: **67 tests passed**, including solver/native/
  Node tests. Clippy with warnings denied passed.

## Accounting and remaining scope

Recorded elapsed preparation windows: original fixture/harness work **415.23 s**,
checked-binding implementation/replay **357.42 s**, and new-task preparation
**137.75 s**. These sum to about 15.17 minutes of explicitly scoped wall time, not
human labor, implementation token cost or the full history. Earlier compiler work,
initial protocol design and installation effort remain unmeasured. Supplied
contracts/tests are setup work; the trial does not pretend the agent authored them
for free or establish amortized total-cost parity.

There is one model, four new assistant-authored tasks, two repetitions and a
tool-denied text-proposal/controller workflow. Tasks are held out from earlier model
trials, not independently authored/reviewed. Fresh sessions include common harness
context, so these ratios are not pure source-length ratios or an end-to-end autonomous
development measure. Collections remain unsupported. Large application performance,
record composition, tooling and owner adoption remain unestablished.

The proofs trust the compiler/lowering, solver and declared contracts. Emitted JS
is tested, not formally proved equivalent; DOM/network/async ownership remain
application adapter boundaries. The separate browser demo already uses generated
transitions, but these maintenance trials are bounded modules, not production changes.

## Decision

Continue the browser direction for invariant-bearing application state logic.
The evidence now supports a concrete benefit: an agent can write near-ordinary
TypeScript-shaped transition bodies and obtain source-contract proofs at modest
incremental model effort on the measured workload.

The next investment test should be an owner-selected browser project change with
prospectively accounted contract-authoring and integration effort. This planned
comparison is finished; another synthetic round is not needed to restate its result.
