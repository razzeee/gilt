# Elm and seven prior language arms on search completion

Two pure policy expressions, two fresh sessions per language and task,
one public-feedback repair if needed. The first edit decides whether to
publish a success; the second decides whether a request remains pending after
a failure, including stale tickets and retryable failures. Each submission
gets four public and 96 withheld input combinations. Epochs and tickets are
specified as 0..255; tests sample five values of each. These are policy tests,
not DOM, HTTP, or promise-scheduling tests.

| Arm | First pass | Final pass | Model input / output tokens including repairs |
|---|---:|---:|---:|
| Elm | 4/4 | 4/4 | 6,850 / 140 |
| Strict TypeScript | 4/4 | 4/4 | 6,892 / 96 |
| gilt-web | 3/3 returned | 3/3 returned | 5,167 / 51 |
| Rust | 4/4 | 4/4 | 6,854 / 122 |
| Rust + Verus | 4/4 | 4/4 | 6,944 / 66 |
| Roc | 4/4 | 4/4 | 6,902 / 126 |
| Mojo | 4/4 | 4/4 | 6,848 / 72 |
| Valen | 1/4 | 2/4 | 12,439 / 161 |

One of four scheduled gilt-web sessions failed in transport before returning
a proposal. Totals cover measured responses only. Every executable agent
submission passed both corpora. The three first Valen rejections were compiler
panics during call resolution. Both unsuccessful final Valen proposals mixed
`&bool` and `bool` in conditional branches. This scalar comparison uses native
Valen expressions and C only to print grading output. None of these failures
demonstrates an incorrect executable state transition.

Elm used `Idle Int | Loading Int` with pattern matching; strict TS, Rust and Roc
also got tagged states. Other arms used scalar arguments. Each reference passed
both suites. Each compiler rejected a string in place of a boolean (`gilt-web`
rejected the string syntax). Elm also rejected a separate omitted-`Idle` control.
In both tasks a well-typed control added an exception for ticket 7. All six
non-proof arms compiled it and passed the public examples; the withheld cases
caught it. Both proof arms rejected it before execution. For publication the
gilt-web counterexample was Loading, epoch and ticket both 7, retry false.

The semantic controls were deliberately wrong; agents did not produce them.
Both proof arms received the exact protected formula, which gives them useful
implementation guidance as well as a stronger gate. This is evidence about
which errors each gate detects, not a population ranking or a measurement of
contract-authoring cost. Only Elm, TS, and gilt-web were executed as generated
JavaScript; the other arms compare policy behavior, not browser deployment.

Protocol, controls, prompts, responses and grades: `evidence/frontend-search-matrix/`.
Runner: `scripts/frontend_search_matrix.py`.
