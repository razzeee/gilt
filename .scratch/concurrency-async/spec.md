# Run bounded tasks and asynchronous operations in gilt

**Status:** ready-for-agent

## Problem Statement

A browser search can finish after the user cancels or starts another search. A native application can keep reading or allocating after its caller gives up. Ignoring an old result protects the display, but the operation may still hold resources. Running work in parallel also introduces conflicting writes and uncertainty about which errors reach the caller.

## Solution

Give each task a parent scope, a completion result and a bounded lifetime. Start with cooperative execution, explicit cancellation and bounded channels. Extend the same rules to a native worker pool and browser callbacks. Demonstrate a two-source search in which only the current request can publish, every child has an observed outcome and resource use remains bounded.

## User Stories

1. As an application developer, I want to start two independent operations together, so that one slow source does not delay starting the other.
2. As a caller, I want all child outcomes accounted for at scope exit, so that failed work cannot disappear.
3. As a user, I want cancellation to invalidate old results immediately, so that a late response cannot overwrite a newer search.
4. As a parent task, I want a child failure to stop its siblings, so that unnecessary work releases its resources.
5. As a developer, I want to distinguish cancellation, timeout and failure, so that I can choose a retry policy.
6. As a runtime author, I want cancellation points documented, so that I can reason about which effects may already have occurred.
7. As a producer, I want a full channel to apply backpressure, so that a slow consumer cannot cause unlimited buffering.
8. As a consumer, I want to distinguish a closed channel from a pending read, so that I can finish after the last item.
9. As a developer, I want to move a buffer into a task, so that I can process it without copying.
10. As a maintainer, I want conflicting captures rejected before execution, so that two workers cannot write through aliases.
11. As a browser user, I want work to yield between batches, so that keyboard input and cancellation remain responsive.
12. As an operator, I want limits on workers, tasks and pending bytes, so that concurrent requests fit a known budget.
13. As a tester, I want to replay a particular completion order, so that I can reproduce an intermittent failure.
14. As a reviewer, I want to know which schedules were checked, so that a bounded test cannot be mistaken for a universal proof.
15. As a library author, I want to know when a host operation has actually stopped, so that I can release its buffers safely.
16. As a developer, I want a diagnostic that identifies both conflicting uses, so that I can repair the ownership error without guessing.

## Implementation Decisions

- [REQ-scope] Introduce explicit task scopes in application programs. A child belongs to exactly one scope. Starting work yields a typed handle. Observe each completion once through join or scope cleanup. Reject escaping handles and detached children. Every normal, error or cancellation exit must account for all children before releasing their storage.
- [REQ-outcomes] Define pending, running, cancellation requested and terminal states. A task reaches exactly one terminal outcome: success, failure, cancellation or deadline expiry. Serialize competing completion and cancellation decisions. Once accepted, a terminal outcome cannot be replaced. Retain the first accepted failure as the primary error and report sibling outcomes in creation order.
- [REQ-cancel] Propagate parent cancellation and the earliest monotonic deadline to children. Cancel siblings on the first unhandled failure. Check cancellation at suspension, channel operations and documented cooperative checkpoints. Wake pending tasks and request host cancellation where available. Invalidate publication immediately when cancellation wins. Keep storage live until the host confirms completion or releases its references.
- [REQ-effects] State which effects have committed before cancellation. Never imply that cancellation reverses a completed external action. Avoid automatic retries. If a host call cannot safely stop, report it as pending cleanup and prevent scope completion until safe. Reject operations lacking a bounded completion or cancellation contract in deadline-required scopes.
- [REQ-transfer] Permit task-local state, immutable shareable values with sufficient lifetime and explicit single-owner transfer. Reject use after transfer, escaping borrowed views, shared mutable captures, unsynchronized writes and suspension with an unsupported live borrow. Check nested values transitively. Identify the conflicting accesses, capture and owner in diagnostics.
- [REQ-channels] Provide bounded first-in, first-out channels with positive capacity, ownership transfer on successful send, backpressure and explicit close. Distinguish pending, closed, cancelled and failed operations. Drain accepted values before reporting an ordinary closed stream. Return ownership on failed sends. Resolve close, send and cancellation races at one documented decision point.
- [REQ-runtime] Start with a cooperative single-worker scheduler and explicit yielding. Add a bounded native worker pool using the same observable task and channel rules. Limit queued work, workers, child depth, live tasks, buffered bytes and outstanding host operations. Reject excess work predictably. Ensure a saturated pool can still run cleanup and receive operations.
- [REQ-browser] Integrate the browser event loop without blocking waits. Bound work per turn, dispose listeners and invalidate outstanding request identities on unmount. Treat abort requests and actual callback completion separately. Route duplicates and late callbacks through the same terminal-state checks as native completions.
- [REQ-publication] Use the reviewed search start, cancel and finish policies with a group identity and distinct source identities. Collect one accepted result per source. Publish the combined result once in source order only if both succeed and the request is current. Preserve prior results on cancellation, decoding failure, stale completion and deadline expiry. Reject identity overflow and reuse while callbacks may survive.
- [REQ-assurance] Keep task creation and suspension outside pure contracts. Prove supported pure admission, state-transition and publication decisions separately. Model a bounded two-child scenario with explicit queue, step and scheduling limits. Record explored schedules, incomplete exploration and counterexample traces. Preserve reviewed policies and distinguish ownership checks, runtime tests and host assumptions.
- [REQ-replay] Record a reproducible trace of logical task IDs, scheduling choices, wakeups, deadlines, cancellation and terminal decisions without payloads. Replay with a deterministic clock and scripted host completions. Report the first divergent event. Bound trace storage and mark truncated traces incomplete.
- [REQ-adoption] Publish support by compiler, host and operation. Reject unsupported modes before publication. Provide runnable native and browser demonstrations, editor ranges and task diagnostics. Compare sequential, cooperative and bounded parallel work in Split after checking equal results. Report cancellation latency, queue depth, retained memory and throughput separately.

## Testing Decisions

Use the compiled two-source application and an independent driver that controls time, host responses and consumer speed. Extend the current browser search lifecycle, native ownership and runtime exit tests. Compare observable outcomes against a small independently written transition model.

1. Complete both sources in either order. Cancel before start, during a wait, between completions and after publication. Deliver duplicate success and failure after remount. Check the exact visible result and one terminal outcome per task.
2. Trigger simultaneous failures, a deadline and blocked sends. Exercise a capacity-one channel with a saturated pool. Confirm wakeup, drain order, ownership on failure and eventual cleanup for cooperating hosts.
3. Move a buffer, then access it in the parent. Capture two overlapping writable views and retain a short-lived borrow across suspension. Require localized rejection. Run legal independent transfers with one and several workers.
4. Delay cancellation acknowledgement while a host still uses a buffer. Check that the view cannot publish, storage remains live and cleanup occurs once after acknowledgement. Verify that a committed effect is never replayed automatically.
5. Enumerate small schedules under declared bounds, replay a deliberately faulty publication decision and truncate the trace. Require an incomplete result for exhausted budgets. Compare a real browser run and a native worker run separately from the bounded model.

## Out of Scope

Detached jobs, distributed task execution, arbitrary preemption, public low-level atomics, general shared mutable memory, automatic rollback of external effects, a universal deadlock-freedom proof and guarantees about uncooperative host scheduling.

## Further Notes

The transition model and deterministic driver can start with existing search decisions. Safe cross-task moves depend on ownership checks. Typed messages depend on the collection and data type work. Real deadlines and cancellable I/O depend on the standard library's host contracts. Browser search can ship with its current adapter before the general scheduler is available.
