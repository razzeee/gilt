# Build and verify applications with the self-hosted gilt compiler

**Status:** ready-for-agent

## Problem Statement

An installed gilt stage can rebuild the compiler on Linux x86-64 without a
native toolchain. A developer still needs GCC to build the full transfer
policy with that stage. The standalone direct backend accepts one unary byte
function returning its argument or a literal. The policy needs several
functions, full-width balances, short-circuit conditions and guarded calls.

Developers also have to order callees before callers, fit programs into fixed
buffers and switch to the Rust compiler for project verification. A failure
can point into a temporary copy of a program. These differences make it hard
to tell whether a repair written with one compiler will work with the other.

## Solution

Use the installed standalone compiler to check, prove, build and run a
reviewed application. Start with the existing full-width transfer policy on
Linux x86-64. Build it directly with its unchanged reviewed JSON contracts,
run its examples and exercise the executable without Rust, Cargo, Python,
Node, GCC, Clang, an assembler or a linker. Keep Z3 available for proofs.

Extend that workflow to declaration reordering, tagged results, tail calls,
larger inputs and projects. Report what was checked, which tools ran and
which source expression needs attention. Keep the production compiler and
independently calculated answers available to check the standalone stage.

## User Stories

1. As an application developer, I want to build the transfer policy from an installed stage, so that I can ship a working native program on a minimal machine.
2. As a maintainer, I want explicit errors for legacy source paths so that discovery cannot silently omit a program.
3. As a developer, I want to select the direct backend explicitly, so that a missing capability cannot silently invoke a different compiler.
4. As a user, I want a list of supported commands and prerequisites, so that I can prepare a machine before starting a build.
5. As a policy author, I want to place a public function before its helpers, so that readers can start with the entry point.
6. As a reviewer, I want consistent name resolution in bodies, contracts and examples, so that moving a declaration does not change what a call means.
7. As a caller, I want stable argument and function selection rules, so that internal dependency ordering cannot redirect a request.
8. As a developer, I want rejected call cycles to identify the participating calls, so that I can repair them without guessing.
9. As a financial application author, I want exact `u64` values through calls and output, so that balances survive a round trip.
10. As a policy author, I want guards to skip unsafe operations, so that an unevaluated division or subtraction cannot trap.
11. As a caller, I want invalid inputs and failed preconditions rejected at entry, so that I never receive an answer outside the proved domain.
12. As a developer, I want nested `Option` and `Result` matches, so that absence and failure remain distinct from a valid zero.
13. As a developer, I want decreasing tail calls to run on a bounded stack, so that large inputs do not exhaust the process stack.
14. As a reviewer, I want to use an existing reviewed baseline without a JavaScript runtime, so that a direct build has a small trusted tool set.
15. As a reviewer, I want changed contracts and removed trusted examples to stop verification, so that a candidate cannot redefine success.
16. As a developer, I want to run examples without compiling JavaScript, so that tests work on the same machine as direct builds.
17. As a developer, I want failures to identify the original file, expression and input when available, so that I can reproduce the problem.
18. As an editor author, I want structured diagnostics with exact source ranges, so that a repair can target the right text.
19. As a project maintainer, I want to check existing edition 1 projects, so that I can use the installed compiler from a project subdirectory.
20. As a test author, I want stable test IDs and selection, so that I can rerun a failing example without claiming the entire project passed.
21. As a project maintainer, I want to build a selected program after project verification, so that I can distribute the intended executable.
22. As a module author, I want imports checked against the declared dependencies, so that a helper cannot rely on undeclared visibility.
23. As a reviewer, I want callers proved against established callee contracts, so that an implementation detail cannot silently become a guarantee.
24. As a contract author, I want an insufficient contract distinguished from a real counterexample, so that I know whether to strengthen a guarantee or fix a body.
25. As a CI operator, I want timeouts, missing tools and malformed proof responses to block publication, so that an incomplete run never appears verified.
26. As a release engineer, I want failed builds to preserve existing outputs, so that a rejected change cannot damage the last good release.
27. As a compiler contributor, I want to compile sources and images larger than the current fixed buffers, so that I can extend the compiler in gilt.
28. As a developer on a small machine, I want memory and temporary storage to follow the input size, so that supporting large applications does not penalize small edits.
29. As a distributor, I want to move an installed stage between compatible hosts, so that it does not depend on the bootstrap machine's absolute paths.
30. As a compiler maintainer, I want two successive direct rebuilds and an independent C bootstrap to keep working, so that I can detect drift in either route.
31. As a reviewer, I want each artifact tied to its source, contracts and compiler, so that I can distinguish source proof, execution and translation validation.
32. As a browser developer, I want the existing JavaScript and Wasm routes preserved, so that native work does not break browser deployments.

## Implementation Decisions

The following IDs identify requirements for local tickets. Each milestone
must work through the installed command. The first milestone is independently
useful and does not depend on completing project support.

### 1. Build the transfer policy directly

- [REQ-transfer] Use the existing transfer program and reviewed JSON baseline unchanged. The installed stage must prove it, run its examples and produce a working Linux x86-64 executable through `build --backend direct`. Support the existing `can_transfer`, `debit`, `credit` and `transfer_laws` interfaces. Do not special-case these names, source text or example values.
- [REQ-tools] Start from an installed stage. The direct application workflow must run without Rust, Cargo, Python, Node or external native build tools. Keep Z3 separate. List required host utilities and diagnose a missing dependency by operation before publication. Keep the C default and never substitute it for an explicit direct request.
- [REQ-scalars] Lower `bool`, `u8` and `u64` arguments, locals where supported, literals and results with their declared types. Preserve checked executable arithmetic, comparison, conditional evaluation and short-circuiting. Preserve mathematical integer semantics in specifications, including sums exceeding `u64`.
- [REQ-calls] Support multiple functions, several arguments, nested calls and repeated helper calls. Preserve source argument order, evaluate each argument once and keep the public entry order independent of the order used to prove or emit functions. Preserve the existing decimal request and response protocol for scalar programs.
- [REQ-boundary] Check entry selection, arity, integer ranges, boolean encodings and ordered preconditions before returning a result. Reject malformed or incomplete input and distinguish input failure from clean EOF. Preserve runtime safety checks after proof. Specify exit statuses and output for a failing record following successful records.
- [REQ-baselines] Read existing reviewed JSON snapshots in the standalone workflow without Node. Retain strict schema and number checks, duplicate-key rejection and exact comparison of signatures and contracts. Keep reviewed source baselines and their example protection. Verification must never generate, overwrite or weaken the baseline it checks.
- [REQ-examples] Execute pure examples from the installed stage without Node. Preserve test names, expected semantics and failure locations. Distinguish running examples from exhaustive checking and symbolic proof. Never replace a requested exhaustive check with sampling.

### 2. Resolve and diagnose complete programs

- [REQ-resolution] Collect declarations before checking uses in bodies, specifications and examples. Accept forward references in acyclic programs. Diagnose unknown or duplicate names, type and arity errors, and unsupported cycles at their original uses. Preserve the existing exception for supported decreasing self-recursion.
- [REQ-order] Separate dependency order from declaration order. Preserve existing baseline comparison rules when declarations move. If a reviewed format protects order, report a baseline mismatch rather than silently normalizing away a protected edit. Compare reordered candidates with independently reviewed inputs for that order.
- [REQ-lowering] Implement the standalone path in gilt. Carry resolved function identities, widths, source spans, checks and control flow through lowering to the existing direct emitter. Keep the Rust interpreter and compiler independent. Preserve the standalone C, JavaScript and Wasm routes and their explicit capability limits.
- [REQ-diagnostics] Report the original source name, byte range and relevant expression for scanner, resolution, type, contract and lowering failures. Report the failing function and replayable input for concrete proof failures when available. Preserve exact decimal integers in structured reports. Never present an internal temporary filename as the user's input.
- [REQ-tagged] Support constructing, passing, returning and matching `Option` and `Result` values, including nested matches and mixed-width payloads within the language's type rules. Preserve the documented native representation. Reject invalid tags and out-of-range payloads at the boundary.
- [REQ-tail] Support the existing direct decreasing tail-call form, including simultaneous argument updates and calls to nonrecursive helpers. Check the measure under the reviewed contract and retain the runtime decrease guard. Reject other recursion explicitly.

### 3. Run projects and modular proofs

- [REQ-project] Discover the nearest edition 1 manifest within the existing project boundary. Honor source selections and project-relative paths. Accept only `.gilt` sources. Reject `.proof` explicitly on direct input and during discovery under the [standalone release policy](../standalone-release/spec.md). Keep each listed source a separate program. Preserve the distinction between explicit legacy file commands and edition 1 semantics.
- [REQ-commands] Provide standalone project `check`, `test` and `verify`. Match production behavior for formatting and lint gates required by verification, warning policy, trusted examples, contract maps, test listing, exact and filtered test selection and rerunning failed selections. Report the scope of each run. Reject unsupported options before checking a narrower scope.
- [REQ-trust] Keep the manifest, contract snapshots and trusted example files independent of the candidate. Support the existing trusted Git reference check when requested, with Git required only for Git-dependent operations. Detect changed or missing protected inputs. Never accept candidate examples as substitutes for missing trusted examples.
- [REQ-project-build] Allow `build` in an edition 1 project to select a manifest source explicitly and use its reviewed inputs. Reject ambiguous entry selection and sources outside the manifest. Gate project publication on successful project verification and identify the selected program and verification scope in the build report. Preserve the single-file build interface.
- [REQ-imports] Support the existing workspace manifest and change notification protocol. Resolve only directly imported signatures, reject invalid dependencies and recheck affected modules after notifications. Keep workspace type checking separate from project proof and executable linking. Do not infer imports between independent project sources.
- [REQ-modular] Keep inline proof as the default. Support `prove --modular` with the production verifier's acceptance rules. Establish callees first, check call safety and preconditions, constrain abstract results only by proved contracts and ranges, and establish concrete non-vacuity separately. Never use a cached caller result to bypass a failed or incomplete callee.
- [REQ-counterexamples] Classify an abstract violation with a concrete query. Replay a real counterexample before reporting it. Report `contract-insufficient` when the implementation is safe but the published contract is too weak. Unknown, timeout, malformed responses and tool failures remain incomplete and block success.
- [REQ-reports] Match the existing project JSON schema, JSONL completion rules and exit statuses for supported commands. Distinguish success, failed checks, invalid invocation and incomplete verification. A stream without its final summary cannot establish success. Preserve documented single-file differences and describe them in command help.

### 4. Remove fixed limits and preserve trust

- [REQ-capacity] Replace the fixed source, token, stack and image buffers that prevent larger valid inputs with checked growth, streaming or bounded chunks. Exercise inputs beyond 64 KiB, 16,360 tokens and two 64 KiB image blocks independently. Diagnose resource exhaustion before publication. Never truncate input, wrap an offset or rely on passing the entire instruction stream as command arguments.
- [REQ-resources] Keep small builds proportional to their workload. In Split, compare clean builds, unchanged runs and body edits on transfer and a larger dependency graph. Check results before timing. Record elapsed time, CPU, peak memory, temporary and retained disk use, and solver cost from separate profiling runs. Keep raw measurements outside the compiler repository and report unavailable metrics explicitly.
- [REQ-portability] Make an installed stage relocatable between compatible Linux x86-64 hosts. Avoid links to absolute bootstrap-host tool paths. Resolve remaining host dependencies on the destination and document them. Keep shell orchestration small and move compiler decisions and data processing into gilt.
- [REQ-publication] Stage outputs privately and publish only after every requested check and target succeeds. Preserve prior outputs on failure. Retain host defaults, repeated target selection, deduplication, deterministic `all`, independent `--emit` selection and the `both` migration diagnostic within advertised capabilities.
- [REQ-evidence] Record compiler and source identities, reviewed inputs, selected target, ABI, backend and artifact digest. Report source proof, startup checks, actual execution and independent translation validation separately. Never infer validation from matching compiler stages, a digest or a successful process start. Block a required check when its scope is unsupported.
- [REQ-bootstrap] Rebuild all compiler components from source twice through the direct route using the previous output as the next installed stage. Compare complete stages, permissions and regenerated scanner data. Preserve scanner proofs, independent rule enumeration and the C seed route. Changes to trusted bootstrap inputs require separate review.
- [REQ-discovery] Document the supported subset, host dependencies, proof scope and command differences in help, user guides and bundled agent guidance. Include runnable transfer and project examples. Keep capability listings consistent with actual invocation results.

## Testing Decisions

Use one primary test boundary: invoke the public commands of an installed
stage in a separate process, then consume the published files as an
application developer would. Run applicable cases through the production
compiler as a comparison. Derive expected answers and negative cases from
the requirement before running either compiler. Agreement between compilers
alone cannot determine correctness.

1. **Transfer acceptance.** Start in a clean directory with the installed stage, the unchanged transfer source, independent reviewed snapshot, Z3 and only the documented host utilities. Exclude compiler source trees, prebuilt application outputs and forbidden tools. Verify the proof, run examples, build directly and drive the resulting executable. Compare authorization, exact funds, insufficient funds, recipient capacity, zero, maximum balances and overflow boundaries against independent arithmetic. Include a second policy with different names and structure. A faulty debit must fail with the original snapshot and publish nothing.
2. **Compiler compatibility.** Extend the existing shared CLI cases and self-host comparison corpus. Cover forward calls in each context, argument order, reordered independent declarations, missing helpers, cycles, wrong arity, malformed options and precise source locations. Compare human diagnostics, structured results, exit status and output preservation. Test unsupported combinations explicitly.
3. **Executable behavior.** Extend the native oracle and tagged and tail-call cases. Exhaust small domains. Use independently chosen full-width boundaries and reproducible generated cases for larger domains. Exercise guarded and evaluated traps, invalid records, all supported tags and both parities of a million simultaneous swaps on a small stack. Label sampled results as samples.
4. **Trust and failure handling.** Mutate candidate bodies, contracts, example files and manifest selections independently. Keep the trusted inputs fixed. Exercise duplicate JSON keys, malformed numbers, solver timeout, `unknown`, partial answers, missing dependencies and interrupted publication. Compare the output directory before and after each failure.
5. **Projects and imports.** Start with existing edition 1 fixtures, test selection cases and workspace change sequences. Compare edited runs with clean runs, including diagnostics. Exercise a local body edit, signature change, removed import, failing trusted example and restoration. Verify a selected program cannot publish when another required project check fails.
6. **Modular proofs.** Reuse the production weak-contract, concrete counterexample and admission cases. Include an unreachable precondition, failed callee and inconclusive solver response. Check that callers stay blocked and that abstract-only failures never appear as concrete inputs.
7. **Capacity and distribution.** Test just below, at and above previous limits with valid inputs that genuinely require the extra space. Exercise controlled exhaustion and truncated input. Move the installation, remove access to its original location, rebuild twice and run the transfer application again. Retain existing C bootstrap, JavaScript and Wasm regression checks.
8. **Measurements.** Follow Split's native edit protocol with separate timing and profiling environments. Record compiler identities, workloads, input digests and cache settings. Compare the current standalone route, the new direct route and production builds where they support the same workload. Report unsupported comparisons and regressions without changing frozen protocols.

## Out of Scope

- Retiring the Rust reference compiler, replacing the C seed, Z3 or the existing browser backends. The [self-hosted compiler plan](../self-hosted-compiler/spec.md) sets the development default and retirement criteria.
- Full parity for every production command, including the language server, editor features, chunk merging, LLVM releases, foreign libraries and non-Linux direct targets.
- New language syntax for imports, cross-module linking, general recursion or a new dynamic ABI.
- Extending numeric runtime verification to arbitrary file or JSON operations, or claiming the standalone runtime proves imperative programs.
- New proof certificate formats, wider independent machine-code validation or a claim that the compiler itself is proved correct.
- Changing the default backend, setting performance targets without measurements, fresh model or token trials, and changes to archived benchmark evidence.

## Further Notes

The first release decision is whether an installed stage can build and run
the full transfer policy under the stated tool restrictions. The full spec
also requires the project, proof, capacity and distribution checks above.
Record each requirement ID in the local tickets that deliver it and check
coverage before implementation. Review the acceptance criteria against the
requirements even when every ID has a ticket.
