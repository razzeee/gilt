# Compact-proof hypothesis — bounded decision gate

Status: task/preflight design; **no model trials launched**. Freeze a source-bound
manifest only after all reference/seed checks pass. Task changes before that
freeze must be recorded; none may depend on model outcomes.

## Claim and scope

Test whether automatic proofs and compact contracts reduce agent proposal cost
relative to Verus, without losing hidden correctness, and whether that suffices
to beat Rust with credible tests. This is an assistant-authored scalar-policy
experiment, not the independent 30-task study or general application coverage.

Four full-width scalar repairs cover a three-way mean, rounded proportional fee,
atomic admission of exactly three reservations, and an aligned bounded window.
They emphasize arithmetic/specification translation that the existing language
supports. Variable-length reservation batches and coupled retry-state returns
remain explicit unsupported anchors (proof-lang coverage 4/6); the scalar tasks
must not be substituted for these anchors.

All arms receive equivalent natural-language/mathematical requirements, public
cases and syntax/API documentation. Only function bodies are editable; protected
contracts and graders cannot be changed. No corrected reference is sent. The
Rust comparator gets 256 deterministic boundary-biased generated cases as well
as examples, not deliberately weak example-only feedback. All arms use the same
visible cases and common hidden behavioral oracle. Hidden cases use a distinct
fixed seed and extra full-width combinations. Tests are assistant-authored too.

## Fixed schedule and accounting

After preflight: two repetitions × four tasks × three arms = 24 measured supported
trials. Rotate arm order by task/repetition. The two unsupported anchors are
reported separately rather than counted as passed or paid-for model trials. No
claim of >=90% broad task coverage follows.

Pin model to openai/gpt-6-astra#medium and compiler/verifier versions to the existing
dependency manifest. Fresh tool-denied sessions, five proposals maximum, 120 seconds
per request and ten minutes per trial. No result-dependent additions/replacements.
Report source/body/prompt bytes separately from measured input/output/reasoning/
cache tokens. Account for failed attempts and incomplete usage; unknown is null.
Separate preflight setup, model time, compiler/proof time, grading and runtime.
Authoring effort is not a controlled human-hours measure.

No combined billed-token metric is assumed. The narrow cost gate compares input
and output components separately; reasoning/cache components must remain visible
and cannot offset a losing component by an arbitrary conversion factor. The
original broader study still requires a validated consumption metric.

## Predeclared investment decision

This small screen can authorize further testing, never a general productivity
claim. Continue the compact-language hypothesis only if:

1. Every matched reference verifies/executes, every incorrect seed rejects, and
   final proof-lang hidden success is >=90% and no lower than either comparator.
2. Across matched complete trials, proof-lang uses >=20% fewer input tokens than
   **each** comparator, output tokens do not increase versus either, and the input
   direction is favorable on at least three of four task groups.
3. Its median controller time is no more than 10% above either comparator; usage
   coverage is >=95%; no seeded contract violation is accepted.
4. A result explained entirely by smaller initial prompts with every arm passing
   first proposal is labeled **compact packaging only**, not proof-mediated repair.

If cost or latency gates fail with complete measurements, stop this particular
compact-scalar productivity bet and investigate the browser pivot. If infrastructure
or proof support blocks a valid comparison, call it inconclusive and identify the
missing prerequisite. Do not count a verifier timeout as evidence of a false
program or quietly weaken the contract. Report task-group variability; four tasks
are insufficient for the original 95%-interval effectiveness claim.

## Conditional browser direction

A browser-oriented TypeScript alternative would need a distinct value test:
compact typed state transitions with checked arithmetic and preserved contracts;
fast JavaScript/Wasm output with an explicit integer representation; incremental
checks/LSP; small structured diagnostics; immutable contract boundaries and
reverified atomic changes. DOM/JavaScript interop and async effects require typed
boundaries, validation and explicit assumptions. Do not imply that arbitrary DOM,
network or JavaScript behavior is proved, or that static types alone enforce the
contracts. Compare against TypeScript strict mode plus credible runtime/property
tests on actual browser changes before claiming superiority. A failed systems
pilot does not establish a browser market or performance advantage.
