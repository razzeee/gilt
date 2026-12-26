# Ledger application-kernel experiment v1

Continue the Verus foundation experiment with one shared multi-function ledger
kernel, not six isolated functions. This is an in-memory native CLI application
slice. It does not claim durable storage, authentication, concurrent writers,
verified compiler correctness, or a production application.

State: sender, recipient, treasury and last accepted monotonic sequence number.
Batch admission is all-or-nothing. Authorized, non-revoked, non-frozen requests
with fresh sequence numbers may transfer the mathematical sum of a variable-length
batch plus a once-per-batch fee. Both recipient and treasury capacity must suffice.
An empty batch may still charge its fee and consume its sequence number. Every
rejection preserves all fields. Duplicate/old sequence numbers never reapply.

Freeze four changes before agent runs:
1. Repair an owner authorization path that ignores revocation.
2. Repair batch accumulation that checks each item against the original limit
   instead of the remaining budget.
3. Repair fee routing that credits the recipient as well as the treasury.
4. Refactor the correct accumulator to traverse the batch in reverse order while
   preserving the same contracts and observable behavior.

Use Rust + public trace tests versus Verus + proof/public trace tests. Share
requirements, initial code behavior, public examples and hidden trace corpus.
Allow only the named implementation body; host-owned signatures, Verus contracts,
specification helpers and CLI driver are immutable. For Verus, exclude proof
escape hatches and verify the complete program after every proposal. Retain
plain-Rust reference implementations with the same executable policy.

Two repetitions per change/arm: 16 supported trials. Fixed model
`openai/gpt-6-astra#medium`, five proposals, 120 seconds per proposal, ten minutes
per trial. Rotate arm order. Keep all attempts, usage components and failures.
Use the already-probed sandbox for compilation/execution and measured tool-denied
sessions. Do not add repetitions based on favorable or unfavorable results.

Before trials: verify and execute both references; reject all three seeded bugs
under hidden grading (also under Verus verification); verify the reverse traversal
reference; check composition of independent body refactors under fixed contracts.
Retain immutable source hashes and record the tested compiler/verifier binaries.

Hidden tests include complete multi-request traces, stale/duplicate requests,
revocation/frozen transitions, balance and sequence boundaries, empty batches,
aggregate overflow, recipient/treasury capacity, and full-state conservation.
Use an independent Python unbounded-integer state oracle. Behavioral trace tests
are not universal proofs. Source-level Verus guarantees are reported separately.

The reverse-refactor requirement needs a structural audit beyond passing tests;
unchanged or still-forward implementations do not satisfy it. This is still
assistant-authored calibration, not the independent 30-task effectiveness study.
Report whether iterations address behavioral bugs or only proof/library friction.
