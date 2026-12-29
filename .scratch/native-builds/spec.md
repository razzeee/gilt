# Build native applications and libraries with a self-hosted gilt compiler

## Problem Statement

Developers and agents pay for C compilation and linking when they rebuild a native gilt program after a small edit. The production compiler invokes GCC. The standalone compiler can rebuild itself from a C seed, but native development still requires a C toolchain. The two compilers accept different target selections. Neither offers a consistent way to export a C library or tell which properties of a particular binary have been checked.

Users need fast local builds, portable release artifacts and a precise account of what gilt verified. A source proof can pass even when a backend generates incorrect machine code.

## Solution

Give both compilers a common build interface. Start with a self-hosted development backend that writes Linux x86-64 ELF executables directly. Reuse unchanged work on subsequent builds. Offer LLVM for optimized releases and retain the portable C route for bootstrapping and comparison. Extend native support to ARM64, macOS and Windows in tested increments.

Let users request executable, library and object outputs independently of the platform. Record source proof, execution tests and independent translation validation separately for each artifact.

## User Stories

1. As an application developer, I want an omitted target to select my host, so that a local build needs no platform flags.
2. As a release engineer, I want to repeat `--target`, so that I can build an explicit set of targets in one invocation.
3. As a maintainer, I want `--target all` to expand to the full supported set, so that new targets join my coverage automatically.
4. As a user of `both`, I want a diagnostic showing the equivalent native and web selections, so that I can update my scripts.
5. As an agent, I want to discover valid target, output and backend combinations, so that I can choose a supported build before invoking it.
6. As a cross-compiler user, I want a missing SDK, linker or compiler identified by target, so that I can repair my environment.
7. As a developer, I want to choose the output with `--emit`, so that changing an application into a library does not change the target.
8. As a Linux developer, I want a development executable with no external compilation or linking step, so that I can work on a minimal machine.
9. As a developer with an installed standalone compiler, I want to build supported native applications without Rust, Cargo, Python, GCC, Clang or LLVM, so that I can distribute a small development environment.
10. As a compiler contributor, I want a documented bootstrap route from the C seed, so that I can rebuild without trusting a downloaded gilt executable.
11. As a library author, I want a shared library and generated C header, so that an existing application can call reviewed gilt functions.
12. As an integrator, I want static archives and relocatable objects, so that my application can control the final link.
13. As a caller, I want documented representations for integers, booleans and tagged values, so that boundary values survive a round trip through the ABI.
14. As a host application developer, I want invalid arguments and failed preconditions to return an error, so that a bad call cannot terminate my process.
15. As a developer, I want a body edit to reuse unaffected native code, so that the cost of the edit reflects its impact.
16. As a reviewer, I want contract and signature edits to invalidate dependent claims, so that cached builds cannot hide a regression.
17. As an agent, I want edited builds and clean builds to agree on diagnostics and behavior, so that I can trust the faster path.
18. As a developer, I want checked arithmetic, short-circuit evaluation and runtime safety checks across optimization levels, so that release builds preserve gilt semantics.
19. As a release engineer, I want an optional LLVM backend, so that I can use mature optimization and platform tools.
20. As a compiler maintainer, I want to retain the C backend, so that I can compare translations and support hosts without a direct backend.
21. As a browser developer, I want existing JavaScript, view bindings and Wasm builds to keep working, so that native improvements do not break deployments.
22. As a macOS developer, I want Mach-O output for supported Apple architectures, so that I can use the platform loader and linker.
23. As a Windows developer, I want PE executables and DLLs with the required import artifacts, so that native clients can link and run.
24. As an ARM64 user, I want my target tested on a compatible runner, so that I know which applications actually ran.
25. As a reviewer, I want each artifact tied to its source, reviewed baseline, compiler, target and ABI, so that I can reproduce the evidence.
26. As a safety-conscious user, I want proof failures, solver timeouts and unknown answers to block verified builds, so that incomplete proofs cannot pass.
27. As a reviewer, I want an independent checker to detect faulty translations, so that a backend cannot certify its own mistakes.
28. As an agent, I want a failing function, expression and reproducible input when available, so that I can repair a defect without weakening the requirement.
29. As a release engineer, I want a failed multi-target build to leave existing outputs intact, so that I cannot publish a partial release by mistake.
30. As a performance engineer, I want separate cold and edited measurements of time, memory and disk use, so that I can judge the cost of each backend.

## Implementation Decisions

Deliver in the following order. Each milestone must describe its supported inputs, reject unsupported combinations explicitly and pass the relevant external checks before becoming a default.

1. **Shared typed intermediate representation.** Define widths, specification integers, checked operations, control flow, call boundaries, tagged payloads, tail calls and runtime checks. Retain source spans and stable function identities. Introduce the representation for pure functions first, then extend it to imperative programs. Preserve the existing source verifier and independent interpreter. Implement new backend work progressively in gilt.
2. **Target and artifact model.** Separate operating system, architecture, ABI, output kind and backend. Keep `native`, `web` and `wasm`. Default to the host. Accept repeated targets and deduplicate equivalent selections. Remove `both` with migration guidance. Expand `all` deterministically to every target the compiler supports for the requested artifact kind, regardless of locally installed tools. Report the expansion. Fail explicitly if a requested build cannot complete. Preserve existing single-target output names and evidence fields. Use distinct output locations for multiple targets and publish the set atomically. Accept only `.gilt` source files. Reject `.proof` paths before building, including during discovery, as specified by the [source migration](../standalone-release/spec.md). Preserve existing restrictions on web inputs and views.
3. **Direct Linux x86-64 development builds.** Generate machine code and ELF images without an external assembler, compiler or linker for the supported subset. Begin with executable scalar programs, then add control flow, tagged values, tail calls and imperative runtime facilities. Document the first subset that can build the next compiler stage. Keep the C seed usable as an independent bootstrap route.
4. **Incremental native compilation.** Reuse compiled functions and verification results under separate validity rules. Include compiler and runtime versions, target, ABI, relevant options and dependency assumptions in cache validity. Account for inlining, changed layouts, relocations and proof dependencies. A body-only edit may still invalidate a caller's proof. Recover from missing, incompatible or damaged entries with a clean rebuild. Bound retained storage and expose reuse through existing profiling facilities.
5. **Optimized releases.** Emit LLVM IR directly for supported programs. Permit an external LLVM toolchain for optimization and linking. Retain portable C as an explicit fallback. Report the backend actually used. Do not silently substitute a backend when the user requests one explicitly.
6. **Platforms and libraries.** Define the external C ABI before exposing library outputs. Specify symbol visibility, calling convention, fixed-width layouts, tag and payload validity, error status, ownership and ABI versioning. Generate headers and return errors safely at foreign entry points. Support executable, relocatable object, static library and shared library outputs where the platform allows. Extend Linux to ARM64, add Mach-O for macOS and PE/COFF for Windows. Distinguish cross-built, emulated and native-tested configurations. Keep platform SDK and signing prerequisites explicit.
7. **Independent translation validation.** Start with a documented, bounded class of scalar functions. Check the actual emitted instructions against source semantics through an independent decoding and checking path. State input coverage and assumptions. Bind results to the artifact digest. Report unsupported, incomplete, failed and successful checks separately. A request requiring translation validation must fail unless that check succeeds.

Across all milestones, retain reviewed contracts and independent examples. Keep verification dependencies such as Z3 separate from native code generation. Preserve the distinction between ordinary runtime builds and verified builds. Update command help, machine-readable evidence, user guides and bundled agent guidance with each capability.

## Testing Decisions

Use one primary test boundary: invoke the public compiler commands, then consume their outputs as a user would. Run the same applicable cases against the production compiler and a rebuilt standalone stage. Inspect exit status, diagnostics, evidence and published files. Execute programs, load libraries or link objects with independent clients. Avoid assertions about internal IR shapes, register choices or cache data structures.

- Extend the existing unified build, web view and Wasm cases for default, repeated, aliased, obsolete and unsupported targets. Test `all` with missing prerequisites, conflicting output paths and a late failure. Confirm that no partial release appears.
- Extend native differential, tagged union and tail-call tests. Compare finite domains exhaustively and full-width boundaries with independently computed results. Include arithmetic traps, invalid tags, short-circuiting, caller preconditions and million-step recursion on a small stack.
- Extend bootstrap fixed-point tests. Build a supported application with the external compiler tools unavailable. Check that the selected backend ran. Keep the seed rebuild and independent scanner checks.
- Use platform loaders, object inspection tools and independently compiled C callers to check exports, calling conventions, layout, invalid inputs and recovery on the next valid call. Record cross-built artifacts as unexecuted until a compatible runner executes them.
- Extend workspace invalidation and edit-preview cases with body, signature, contract, target, ABI and compiler-option changes. Compare edited builds with clean builds, including failures, diagnostics and repaired results. Test interrupted and corrupt caches.
- Preserve the existing wrong-native-translation regression pattern. Mutate a branch, arithmetic instruction or returned tag while keeping the source proof and expected answers fixed. Require the independent checker to reject the faulty artifact. Include a mutation with a new digest to distinguish semantic checking from integrity checking.
- Compare cold builds, no-op rebuilds and repeated edits on the same host and inputs. Record elapsed time, CPU time, peak memory, artifact size and retained cache bytes separately from solver time. Run Split's basic three-round parity check after each change. Keep performance comparisons in Split.

## Out of Scope

- Replacing Z3, proving the entire compiler correct or claiming universal equivalence from sampled execution.
- Removing the C seed, portable C backend, independent Rust implementation or existing browser backends.
- Hot reload, a stable internal gilt-to-gilt dynamic ABI and automatic bindings for each foreign language.
- Mobile app packaging, additional operating systems, app-store distribution and signing automation.
- New agent or token trials and changes to frozen benchmark protocols.

## Further Notes

The first usable milestone is a Linux x86-64 development executable produced by an installed gilt compiler without external native build tools. A seed rebuild may still require GCC. The ability to rebuild the compiler using the direct backend is a later acceptance criterion. Report both milestones separately.

The existing production and standalone compilers accept different target sets. Migrate their callers together. Keep the default release backend unchanged until correctness, build cost and runtime comparisons justify a change.
