# Build applications with a checked standard library and explicit host effects

**Status:** ready-for-agent

## Problem Statement

The imperative runtime can read lines, inspect bytes and write output. Pure policies can prove decisions about values. An application author still has to connect those decisions to files, clocks, serialization and network responses while handling partial reads, failed writes and malformed input. Those failures can invalidate an otherwise correct application.

## Solution

Provide a small versioned standard library with typed results and explicit host services. Demonstrate a native program that reads a bounded configuration, fetches a labeled reading from a local service, checks it against a reviewed policy and replaces a report only after the entire result is valid. Reuse the policy and data contract with a browser host.

## User Stories

1. As a developer, I want to import only the services I use, so that a pure policy stays independent of its host.
2. As a library user, I want discoverable signatures and examples, so that I can tell which errors each operation returns.
3. As a caller, I want to distinguish EOF, empty data and a failed read, so that I do not accept truncated input.
4. As a file processor, I want bounded streaming, so that a large file does not require an equally large allocation.
5. As a user, I want failed report generation to preserve the last valid report, so that I can retry safely.
6. As an application author, I want exact typed JSON decoding, so that an identifier cannot lose precision across hosts.
7. As a reviewer, I want decode failures to identify the field, so that I can diagnose a changed schema without exposing the full input.
8. As a developer, I want monotonic deadlines, so that adjusting the wall clock cannot extend a timeout.
9. As a network client author, I want finite response limits, so that a stalled or oversized response produces a controlled failure.
10. As an operator, I want resources closed after any failure, so that repeated requests do not exhaust the host.
11. As a tester, I want deterministic substitutes for clocks and input services, so that I can replay failures offline.
12. As a browser integrator, I want unavailable services reported before publication, so that a build cannot depend on native filesystem access.
13. As a verifier user, I want the report to identify the exact policy and assumptions, so that I know which application behavior still needs execution tests.
14. As a maintainer, I want library upgrades to invalidate affected checks, so that a changed dependency cannot reuse an obsolete result.
15. As a distributor, I want unused services omitted, so that a numeric application does not acquire a networking dependency.

## Implementation Decisions

- [REQ-modules] Define a versioned standard library namespace with explicit imports and per-target capabilities. Separate pure operations from file, stream, clock and network effects. Resolve supported library calls through the compiler and record the selected library identity. Retain independent edition 1 sources and existing workspace visibility rules.
- [REQ-effects] Declare required host services at the application boundary and propagate them through calls. Reject effects in pure expressions, examples that require purity, contracts and proof queries. Require only declared services at startup. Describe host enforcement and limitations without claiming an operating-system sandbox.
- [REQ-errors] Return typed success or failure for recoverable operations. Distinguish invalid data, missing resource, permission denial, EOF, interruption, timeout, size limit, unsupported capability and host failure. Preserve operation, relevant location and progress on partial transfers. Keep stable machine-readable categories separate from host messages. Avoid echoing raw payloads and private configuration.
- [REQ-streams] Support bounded byte reads, writes, flush and close, including standard input, output and error. Define short transfers, zero progress, interruption and EOF. Distinguish bytes from validated UTF-8. Preserve incomplete multibyte sequences across chunks. Retain legacy line and raw byte behavior.
- [REQ-files] Provide scoped access to caller-selected files with explicit read, create and replacement modes. Release handles on all exits. Stage a replacement alongside the destination and commit only after successful validation, writes, flush and close. State platform assumptions, distinguish visibility from crash durability and report an uncertain commit state when appropriate.
- [REQ-json] Use the browser application's reviewed schema and numeric conventions for shared data. Decode and encode bounded records and lists, preserving exact integers, field optionality, null and text. Reject duplicate keys, invalid Unicode, unsupported nonfinite numbers and excessive depth, size or item counts. Report the failing path. Define deterministic output and prevent partially decoded values from escaping.
- [REQ-time] Separate wall timestamps from monotonic elapsed time. State units, epoch, resolution and checked duration arithmetic. Apply one absolute monotonic deadline across a request. Supply controllable time for tests. Pass logical time into pure policies explicitly.
- [REQ-network] Start with a bounded HTTP GET client through established host libraries. Require explicit destination configuration, normal certificate and hostname checks for HTTPS and disabled redirects by default. Allow cleartext loopback for the local fixture. Bound connection time, total time, headers and decoded body size. Distinguish transport errors, status codes and decoding errors. Do not retry implicitly.
- [REQ-limits] Bound open handles, pending bytes, allocations and response sizes. Use ownership rules for streams and buffers. Release resources on early return and partial initialization. Make budget exhaustion reproducible with small configured limits. Keep unused host dependencies out of minimal programs.
- [REQ-review] Protect imported interfaces, schemas, policy contracts, effect declarations and limits. Invalidate affected checks on library or configuration changes. Keep proof status, assumptions, runtime checks and actual host execution distinct. Reject unsupported mandatory proofs and target combinations before changing prior artifacts.
- [REQ-example] Provide the local reading application with deterministic success, malformed, oversized, timeout and failed-write cases. Preserve the last accepted report on precommit failure. Run the same policy with a browser adapter and compare decisions and decoded values. Document production and installed compiler support, help, editor diagnostics and offline setup.

## Testing Decisions

Compile and run the public example using disposable directories, controlled streams, a loopback service and a controllable host clock. Extend the existing runtime line tests, browser decoding cases and durable storage fault tests. Inspect the emitted report with an independent reader.

1. Split every multibyte input at each byte boundary. Force short writes, EOF mid-record, stalled progress and close failures. Check reported offsets, resource counts and previous report bytes.
2. Decode independently authored records on native and browser hosts. Vary duplicate keys, maximum integers, null, oversized lists and malformed text. A round trip through one codec alone cannot establish correctness.
3. Move wall time backwards while monotonic time advances. Stall a response, return a non-success status and exceed the body limit. Confirm the deadline, error classification and cleanup without contacting a public service.
4. Add an undeclared effect or change a protected schema and keep the original review. Require rejection. Change a policy body independently and replay the proof failure without any host calls.
5. Compare a minimal numeric build with one using each service. Record dependencies, size and peak and retained resources in Split. Keep unsupported routes visible.

## Out of Scope

A package registry, arbitrary module linking, a general HTTP server, databases, distributed transactions, implicit retries, custom transport security and formal verification of host services.

## Further Notes

Start with bounded synchronous streams on existing runtime programs. Typed interfaces use the data type milestone. Text uses core Unicode rules. Coordinate shared JSON semantics with the browser milestone. Async adapters can follow without changing the synchronous error contract.
