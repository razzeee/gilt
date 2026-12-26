# Broader Verus changes and contract authoring

Freeze sources and this protocol before model requests. Three new task families:
truncate by popping, prefix maxima via nested loops, and atomic append/revision
update with a full-width rejection boundary. Two repetitions, each with protected
contracts supplied versus contracts authored from prose: 12 trials. These are
assistant-authored engineering tasks, not independent application-owner tasks.

Both modes edit a body; authoring mode also provides an ensures expression list.
Preconditions, types, spec helpers and the host's intended guarantee never change.
A separate protected wrapper calls the candidate and must prove the intended
postconditions from its declared contract. Weak authored contracts cannot pass by
testing alone. False contracts must also verify against the actual implementation.
Proposals cannot insert declarations, proof escapes or new requires clauses.

The authoring prompt initially shows `ensures true`, prose and public examples,
not the host's intended postcondition or reference body. Later full verifier
diagnostics may show a failed wrapper obligation. This measures authoring with
normal verification feedback, not blind specification discovery. Supplied mode
gets the canonical contract. Both modes start without seed verifier diagnostics.

Use openai/gpt-6-astra#medium; fresh tool-denied requests, three proposals maximum,
120 seconds per request, bounded compile/execution through the existing sandbox.
No automatic snapshot assistance in this collection: first identify failure types.
Rotate authoring/supplied order by repetition and task. Preserve unknown usage,
failures and unsupported work; no outcome-dependent replacement requests.

Preflight checks all references over 256 hidden cases plus universal source proofs,
rejects unchanged-state seeds, and rejects weak contracts paired with correct bodies.
Visible tests use 48 cases with distinct RNG seeds; prompts show four examples.
Structure checks require pop/while for truncate and nested while loops for maxima.
Inspect successful final sources; token counting is not evidence of structural work.

Report model usage components separately, attempts, compiler versus proof failures,
controller/verifier time and paired task-level authoring overhead. Rust and proof-lang
are not measured arms, so this cannot establish overall parity or a language winner.
Fixture development compiler failures remain in broad-proof-development-v1/v2.
Setup timing coverage starts after fixture design and is incomplete; preflight and
trial timing are measured. Do not label setup free or amortized effort known.

Decision: use the observed failures to choose the next mechanism, preserving all
first-pass successes. No minimum failure quota and no task changes to manufacture
one. If contract authoring creates failures, prioritize specification diagnostics;
if nested/resize proof obligations dominate, investigate their checked automation.
Any new mechanism is developed on this discovery corpus and evaluated on separate
tasks later, never credited retrospectively on these trials.
