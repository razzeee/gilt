# Six-task calibration v1

This is calibration, not the frozen 30-task effectiveness evaluation. Results must
not be pooled with the earlier three-task pilots. No language-foundation decision
will be called a productivity win from six tasks.

Tasks: overflow-safe midpoint repair; capped round-up fee feature; revocation
precedence repair; fee-inclusive settlement composition; monotonic retry-receipt
refactor; all-or-nothing batch admission feature. These cover scalar policy,
interacting amounts, tuple state and a loop over a vector. Retry state is in-memory,
not durable storage. Full persistence remains a separate application-level gap.

Arms: proof-lang with compact proof feedback; Rust with executable example
feedback; Verus with verification feedback. Use the same task requirements and
public examples, fixed `openai/gpt-6-astra#medium`, two repetitions per supported
task/arm, maximum five proposals and 120 seconds per proposal. Rotate arm order
across tasks and repetitions. Reference implementations are never sent to models.
Record usage components, model time, grader time, every attempt and final grades.

Proof-lang's tuple and vector/loop tasks are unsupported and stay in the coverage
denominator. Do not emulate them using unrelated scalar functions. Verus and Rust
references must compile and pass the same hidden behavioral corpus. All Verus
references must additionally verify; verifier failures cannot be waived using
tests. Source proofs do not verify the Rust compiler or host runtime.

For each supported reference, validate the seeded defect where applicable and
an intentionally incorrect zero/false/unchanged-result mutation. Refactors begin
correct; record that rather than falsely describing them as bug repairs.

Sandbox both compilation and execution: isolated user/PID/network namespaces,
read-only toolchain/libraries, temporary candidate workspace, no host home,
repository, credentials or hidden oracle. Set subprocess timeouts and resource
limits. Probe isolation before any generated code runs. The hidden oracle runs
outside the candidate sandbox; only test inputs enter at execution time.

Report unsupported tasks, infrastructure blocks and compiler/verifier failures
separately. A verified candidate and a behaviorally successful candidate are
different outcomes. Hidden boundary and deterministic randomized tests are common
across arms but are not universal proofs. Count all proposals, not just winners.
If all tasks remain one-shot, report insufficient calibration difficulty; do not
claim feedback-mediated gains. Do not add repetitions after observing results.

Setup effort is recorded as artifacts, dependencies and elapsed preparation time;
this is agent setup effort, not a controlled human-hours study. The broader
decision thresholds remain in `../comparative-evaluation-protocol.md`.
