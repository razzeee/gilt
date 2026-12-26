# Aileron collection stress results

Eight ordered-list policies, two fresh one-step sessions per policy and language,
using GPT-6.2 Astra medium. Each policy had 20 public and 64 withheld cases.
The policies cover FIFO consumption, FIFO arrival-position matching, atomic batch
acceptance, newest-first retraction, reset-aware resumption, layered quotas,
last-complete-update replay, and validation of closed rounds. These are
Aileron-inspired isolated functions with numeric IDs and bounded list lengths.

| Language | First accepted during trial | Accepted after repair during trial | Original bodies passing after diagnostic rerun | First-response input / output tokens |
|---|---:|---:|---:|---:|
| Rust | 15/16 | 15/16 | 16/16 | 28,066 / 1,931 |
| Roc RC1 | 14/16 | 16/16 | 14/16 | 28,898 / 2,297 |
| Rust + Verus | 14/16 | 14/16 | 16/16 | 33,214 / 4,356 |

The first Roc batch proposal used `Bool.true`; the first replay proposal used
`Bool.false` and `Bool.true`. Those names do not exist in RC1. Both passed after
one repair. No executable proposal produced an observed wrong answer. No public
pass failed a withheld case.

Three initial evaluations timed out: Rust closed rounds, Verus closed rounds and
Verus replay. Their repair requests failed in transport. After the run finished,
all three unchanged first responses passed the frozen grader when checked
sequentially; both Verus proofs succeeded. This diagnosis does not retroactively
change the timed scores or establish why those timeouts occurred. No extra model
responses were requested. The scheduled run resumed after overlapping controllers
encountered existing trial directories; the counts use the retained proposals
for each scheduled slot.

The proofs cover every input satisfying the length bounds under the supplied
specifications. They do not establish that the specifications implement the
daemon's full policy. The Verus model was given a recursive spec that also
exposes an implementation strategy. Its first responses used 18% more input
and 126% more output tokens than Rust. This excludes preparing and validating
the contracts, and compares first proposals rather than total lifecycle cost.

The collection rules exposed a language API mistake, but did not separate the
arms on semantic correctness. A stronger follow-up would exercise entire
transaction histories: a rejected continuation must preserve pending calls,
a cancellation invalidates an in-flight completion, and a size-limit rejection
must leave a later valid retry possible. Each assertion then depends on what
earlier operations committed, something these isolated functions do not test.

Protocol: `benchmarks/aileron-hard/protocol.md`. Frozen schedule, controls,
responses, grades and diagnostic rechecks: `evidence/aileron-collections/`.
