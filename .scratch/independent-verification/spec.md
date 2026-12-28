# Check proof certificates and native translations independently

**Status:** ready-for-agent

## Problem Statement

A successful solver run still requires trust in the query generator and solver. A successful build also requires trust in code generation. The independent Linux x86-64 decoder checks a single byte input, but the transfer policy uses several full-width arguments and function calls. A reviewer needs to know which claims can be checked again without trusting the component that produced them.

## Solution

Let a reviewer replay a certificate for a precisely identified obligation and separately compare final machine code with the source. Start with Boolean obligations and a narrow scalar instruction set. Expand one supported class at a time. Give unsupported cases an explicit result. Keep ordinary builds available and make requested assurance mandatory.

## User Stories

1. As a reviewer, I want to replay a proof on a different machine, so that I can check the result without the original solver process.
2. As a maintainer, I want the current obligation reconstructed from reviewed inputs, so that a certificate for an easier problem cannot pass.
3. As a contract author, I want an admitted input checked independently, so that an impossible precondition cannot earn a passing result.
4. As a CI operator, I want a missing or truncated proof rejected, so that an interrupted job cannot approve a build.
5. As a developer, I want a list of supported fragments, so that I know which checks I can require.
6. As a policy author, I want full-width arithmetic checked at machine-code level, so that overflow and division behavior survive translation.
7. As an integrator, I want entry selection and argument order checked across calls, so that a correct helper cannot mask a bad calling convention.
8. As a library author, I want tag and payload behavior checked, so that invalid encodings cannot appear valid.
9. As a runtime developer, I want bounded loops and array accesses checked, so that an incorrect branch or index is observable.
10. As a release engineer, I want optimized binaries checked after linking, so that optimization errors are visible.
11. As a developer, I want a concrete input and source expression on disagreement, so that I can reproduce a failure.
12. As an auditor, I want distinct records for proof, replay, execution and translation, so that sampled tests cannot be mistaken for a universal result.
13. As a CI operator, I want resource limits to stop checks safely, so that unfinished validation never publishes a required artifact.
14. As a compiler contributor, I want mutation controls that survive digest updates, so that the checker has to detect a semantic difference.

## Implementation Decisions

- [REQ-obligation] Export a versioned bundle for a pure Boolean function. Identify the source, trusted baseline, semantics, proof mode, function, exact admission and violation obligations, and producer. Reconstruct the expected obligations from the current inputs during replay. Document which source translation remains trusted.
- [REQ-replay] Use an independently implemented checker for a documented propositional certificate format. Check every inference and the final contradiction against the expected violation query without invoking the producing solver. Check a concrete admission witness against source semantics. Reject empty, partial, substituted or unused required proofs.
- [REQ-policy] Expose generation, offline checking and required replay through public commands with human and machine-readable outcomes. Record the checker version, supported fragment and limits. Keep ordinary Z3 verification intact. Fail required checks on unsupported fragments, unknown answers, malformed data, budget exhaustion or checker failure, including cache hits.
- [REQ-wide] Extend independent Linux x86-64 translation checking to a defined straight-line `u64` subset. Compare decoded effects, returned values and traps against independently derived bit-vector semantics over the entire admitted domain. Represent any additional solver trust separately from certificate replay.
- [REQ-branches] Cover multiple scalar arguments, comparisons, short-circuit branches and checked arithmetic on each reachable path. Validate preconditions and distinguish out-of-domain entry rejection from traps inside the domain.
- [REQ-calls] Check an acyclic caller and callee from the final image, including entry indices, argument order, return values and state restoration. Demonstrate a full-width guarded transfer decision on a supported public build. Reject unmodeled instructions and unresolved targets.
- [REQ-tags] Check at least one mixed-width `Result` and one `Option` match, including legal payloads, malformed encodings and the observable rejection path. State layout assumptions explicitly.
- [REQ-runtime] Check a bounded imperative program with a loop, array access, assertion and observable output. State input, memory, loop and I/O bounds. Return incomplete when a reachable path exceeds the model. Never extrapolate beyond a checked bound.
- [REQ-optimized] Validate a documented scalar subset of final linked LLVM builds at both unoptimized and optimized settings. Verify the link between the public entry and checked computation. Identify any trusted runner or external call boundary. An IR comparison alone cannot establish final-byte equivalence.
- [REQ-evidence] Bind each result to exact inputs, checker configuration and artifact bytes. Report assumptions, coverage, proof status, replay status, execution status and translation status separately. Provide the function, original expression and replayable input for confirmed disagreements. A failed required check preserves existing outputs across all targets.

## Testing Decisions

Use the public prove, build and validation commands and an independent consumer of their evidence. Reuse the native oracle, translation mutation cases, baseline controls and modular counterexample classifications.

1. Replay a valid Boolean proof with the producer unavailable. Negate the goal, change a premise, remove a step, corrupt the witness and substitute another valid bundle. Each must fail for the intended reason.
2. Exhaust small domains. For full-width functions check independent boundary results and replay concrete disagreements against the executable. Include zero divisors, overflow, swapped arguments, skipped branches, bad tags and an out-of-bounds write. Samples serve as controls only.
3. Change a final instruction and refresh its digest. Require a localized disagreement for a supported mutation. Distinguish unsupported decoding from semantic failure. Repeat on optimized output.
4. Exercise missing tools, timeouts, truncated streams, invalid budgets and stale cached evidence. Check exit status, reports and unchanged prior artifacts. Run existing proof, direct, C, LLVM, JavaScript and Wasm regressions where applicable.

## Out of Scope

Proving the entire compiler, replacing Z3, general machine-code verification, arbitrary operating-system effects, universal loop proofs and treating a Boolean proof checker as a certificate checker for all integer or array theories.

## Further Notes

The first deliverable is offline Boolean replay. Translation work can proceed independently on existing public builds. Publish the exact scope of each claim even when every check succeeds.
