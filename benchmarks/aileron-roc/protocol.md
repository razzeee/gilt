# Aileron lifecycle decision microbenchmark

Freeze before agent requests. Compare two task bodies in ordinary Rust, Roc RC1
and Rust/Verus using the current host's Rust 1.98.1 and October Verus release.
Each cell gets two independent one-shot tool-denied gpt-6.2-astra/medium requests.
Rotate arms per task/repetition. No replacements, no checker feedback. Report first
proposal success, input/output, reasoning, elapsed request and check time; timing
is descriptive, not steady-state inference or daemon latency. Prefer Roc on
measured effort only if it uses fewer input AND output tokens without fewer
successful trials than plain Rust. Tests and proof are different guarantees.

Source: Aileron's ToolConversation::remember and ::complete. Extract their
decision gates, preserving error precedence and idempotent completion, not the
whole daemon. Host supplies call count, ID-validation and size-validation outcomes
and applies the selected action. No proof of JSON, IDs, locking, epoch allocation
or a live daemon. Task A: stale / invalid count / invalid IDs / invalid context /
store. Task B: stale / clear (even if nothing pending). Same requirements, input
domains, ABI, seeded wrong implementation and test oracle for every arm. Both
tasks use the same five-field request envelope. Contracts supplied rather than
invented by each agent. Count/source the additional Verus spec and Roc platform
and Rust ABI; do not treat prewritten glue or contracts as free agent output.

Reference preflight and one ordinary semantic mutant per cell must exercise the
actual language tools. For Verus require successful verification and native
execution; for Roc build an actual archive and run it from a Rust executable.
Finite cases cover equal/stale/forward tickets, u64 boundaries and all validation
flags. Keep all trials including invalid outputs and unavailable measurements.
This is not an independently authored, general language productivity ranking.
