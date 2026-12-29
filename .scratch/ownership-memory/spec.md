# Track ownership, last use and bounded storage in gilt

**Status:** ready-for-agent

## Problem Statement

A native program can borrow bytes inside a block. Today the closing brace ends the borrow. A developer who has finished reading a header must rearrange the program to write through its owner. Choosing between two buffers introduces a harder question: which writes are safe while the selected view remains live? Growing storage can also invalidate a view even when the new capacity covers its entire range.

## Solution

Let developers select a view conditionally and use the owner again after the last reachable use. Extend those rules to a bounded, growable byte buffer with one owner. Demonstrate a packet reader that selects one of two inputs, reads a header, reuses the storage and recovers from a refused allocation.

## User Stories

1. As a parser author, I want to reuse a buffer after the last header read, so that I can avoid copying the packet.
2. As a developer, I want to choose a view from two inputs, so that I can share one decoding routine.
3. As a reviewer, I want every possible owner protected, so that a branch cannot conceal a conflicting write.
4. As a developer, I want to read through overlapping shared views, so that independent checks can inspect the same bytes.
5. As a runtime author, I want disjoint exclusive ranges to remain usable, so that I can update separate packet fields.
6. As a maintainer, I want later loop iterations considered, so that a write cannot invalidate the next read.
7. As a developer, I want a diagnostic to connect the borrow, conflict and later use, so that I know where to shorten the lifetime.
8. As an application author, I want to transfer ownership explicitly, so that I know who releases the buffer.
9. As an operator, I want a per-program storage limit, so that a malformed length cannot consume all available memory.
10. As a caller, I want failed growth to preserve the original bytes, so that I can retry with a smaller request.
11. As a library author, I want initialized bytes distinguished from spare capacity, so that a read cannot expose old storage.
12. As a verifier user, I want to prove bounds under a reviewed guard, so that I can distinguish safe indexing from an allocation failure.
13. As a distributor, I want unsupported ownership operations diagnosed before output, so that an older toolchain cannot silently weaken the checks.
14. As a performance engineer, I want live, retained and peak bytes reported separately, so that I can evaluate storage reuse.

## Implementation Decisions

- [REQ-live] Extend the imperative dialect. Compute the last reachable use on each control-flow path, including loop back edges, early exits and uses through another view. End a borrow only when no continuation can use it again. Retain the enclosing scope as an upper bound. Preserve valid scoped programs after the [migration to `.gilt`](../standalone-release/spec.md).
- [REQ-origins] Allow conditional selection between compatible views. Evaluate the condition and selected range once. Carry every possible owner and range through joins and reassignment. Protect both possible owners while a selected view remains live unless control flow rules one out. Reject escapes past any possible owner's lifetime.
- [REQ-access] Preserve positive counts, checked dynamic ranges, overlap of shared views and disjoint exclusive access. Shared views bar owner writes. Exclusive views also bar owner reads. Check conflicts against all live views, including derived views. Reject definite conflicts statically and retain runtime guards for supported dynamic range checks.
- [REQ-owner] Give each growable byte buffer one owner. A move transfers responsibility and invalidates the old binding. Reject copying ownership, use after move, moving or releasing a borrowed owner and using a view after invalidation. Require explicit copying for independent storage. Reject ambiguous ownership after a branch until all paths initialize the binding.
- [REQ-storage] Separate length from capacity. Expose creation, checked reads and writes, append, reserve, truncate and release. Initialize newly visible bytes. Check size calculations and a configurable byte budget before allocation, including temporary space during growth. Reject invalidating mutations while borrowed even when the allocator could grow in place.
- [REQ-failure] Make allocation refusal observable and recoverable. Preserve ownership, contents, length and capacity after failed growth. Release storage exactly once on ordinary exit, early return and recoverable error. Specify cleanup boundaries for terminating traps. Reuse an allocation only when no live reference can observe the old contents.
- [REQ-proof] Keep ownership checks mandatory in ordinary and verified builds. Extend numeric verification to supported conditional slice bounds and separation on each reachable path. Preserve runtime guards after proof. Protect owner selection, moves, limits and borrow scopes in reviewed runtime inputs. Reject unsupported dynamic allocation proofs explicitly. A bounds proof assumes the stated storage exists.
- [REQ-diagnostics] Report the original owner, borrow, conflicting operation and relevant later use, including a loop or branch when it matters. Distinguish invalid lifetime, range violation and budget failure. Include a replayable numeric input when available.
- [REQ-targets] Start with native C and direct Linux x86-64 programs. Publish the exact subset for production and installed compilers, including verification. Reject unsupported combinations before publication. Update language guidance, editor ranges and the packet example without changing pure function semantics.
- [REQ-cost] Compare a copying reader with the checked reuse version on identical packet streams in Split. Record allocations, copies, peak and retained bytes and elapsed time in separate profiling and timing runs. Check output and error parity first.

## Testing Decisions

Drive the public runtime command in ordinary and verified modes, then run the emitted program. Extend the existing shared and exclusive byte range tests with an independent model of live byte positions.

1. Select either owner, write before the final use and require rejection for each possible conflict. Move the write after the last use and require acceptance. Add a later loop read to make the earlier write invalid again.
2. Compare overlapping, adjacent, empty and overflowing ranges. Change a guard under the original review. Require rejection or a replayable violation according to the changed expression.
3. Force failure at creation and each growth boundary. Check old contents, retry, move and exit. Use independent allocation counters to detect double release and lost storage.
4. Compare emitted bytes and exit status with a copying reference. Check diagnostics and unchanged prior outputs on unsupported routes.

## Out of Scope

General raw pointers, arbitrary pointer arithmetic, shared mutable ownership across tasks, a garbage collector, custom destructors and proofs of allocator availability.

## Further Notes

Last-use analysis can start on fixed buffers. Collections use the ownership and storage rules for growth. Task transfer requires a separate concurrency check. The type system specification owns immutable string semantics and public string interfaces.
