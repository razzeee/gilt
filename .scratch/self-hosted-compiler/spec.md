# Develop and ship the self-hosted gilt compiler without Rust

## Problem Statement

I can rebuild a compiler written in gilt, but I still need the Rust compiler
to run exhaustive file tests, prove imperative programs and use the language
server. Switching compilers can also change the evidence I receive. For
example, a standalone build can pass its source proof while reporting that
it skipped independent translation validation. I need to know which checks
ran before I can trust a build or change my development workflow.

## Solution

Make the self-hosted compiler capable of building, testing and developing
gilt on GNU/Linux x86-64 without a Rust installation. Start with an opt-in
distribution. Move command handling into gilt and expand the supported
workflows until the installed compiler meets the production command
contracts. Use the C seed and self-hosted compiler by default for development.
The [standalone release](../standalone-release/spec.md) remains opt-in for
users until the host meets the promotion criteria below.

## User Stories

1. As a contributor, I want to start with a clean checkout and a documented C toolchain, so that I can build gilt without Cargo.
2. As a package maintainer, I want an archive with every bootstrap input, so that I can rebuild it away from the checkout.
3. As a compiler developer, I want to rebuild a second generation and compare it with the first, so that I can detect changes between generations.
4. As a contributor, I want to edit the compiler and run its acceptance tests without Rust, so that I can check my work locally.
5. As a compiler developer, I want a useful error when my change exceeds a bootstrap limit, so that I can still rebuild with the previous generation.
6. As a user, I want the installed command to work after I move its installation directory, so that I can choose where to install it.
7. As a project owner, I want to initialize and verify a project with the same installation, so that I can start without another compiler.
8. As a maintainer, I want discovery to report every legacy source path so that migration cannot silently narrow project checks.
9. As a developer, I want formatting and lint diagnostics to point to the source expression, so that I can fix the reported problem.
10. As a test author, I want exhaustive checks to cover the declared finite domain, so that a passing example cannot conceal a boundary failure.
11. As a reviewer, I want project verification to identify the files it checked, so that I can distinguish a selection from the whole project.
12. As a reviewer, I want trusted examples and contracts to survive candidate edits, so that a change cannot redefine success.
13. As a developer, I want a concrete input when a proof failure can be reproduced, so that I can reproduce it outside the solver.
14. As a developer, I want modular proofs to respect callee contracts, so that I can change an implementation without changing its callers' assumptions.
15. As an author of imperative programs, I want loop proofs and runtime checks, so that verified binaries retain their safety checks.
16. As a reviewer, I want to replay supported proof certificates offline, so that I can check the recorded proof independently.
17. As a build engineer, I want a required check to block publication when it cannot finish, so that incomplete evidence cannot pass CI.
18. As an application developer, I want native, JavaScript and Wasm outputs to agree on supported inputs, so that I can deploy the same program across targets.
19. As a library author, I want the existing calling conventions preserved, so that my callers can use a rebuilt library.
20. As a release engineer, I want an independent check of generated code, so that a mistake shared by the emitter and its runtime checks can be detected.
21. As an automation author, I want stable exit codes and machine-readable results, so that my existing integrations continue to work.
22. As an editor user, I want diagnostics and navigation after an incomplete edit, so that I can work without a separate Rust installation.
23. As a developer, I want a warm edit to produce the same result as a clean run, so that stale cached proofs cannot hide failures.
24. As a maintainer, I want a record of unsupported commands and targets, so that I can decide when to switch defaults.
25. As a release engineer, I want to restore the previous compiler explicitly, so that a regression does not force users to change their projects.

## Implementation Decisions

### Bootstrap and command handling

- [REQ-scope] Record the production revision and enumerate its public commands, options, output formats, target combinations and documented rejection cases. Track each as passing, failing or untested against the installed stage. Include standalone-only commands separately. Review additions and changes before each release decision.
- [REQ-seed] Preserve the checked-in C seed and the existing direct rebuild route. From a clean checkout and separately from an unpacked archive, build two successive stages with Rust and Cargo absent. Compare generated compiler sources, scanner tables and reproducible stage contents. Run the relocated second stage without access to the first stage or checkout.
- [REQ-language] Add only the language or runtime operations needed by concrete compiler workflows. Cover growing buffers, path and file handling, child process arguments, streams, termination and resource errors as needed. Each change must bootstrap from the previous supported stage or include a reviewed intermediate generation. Preserve the C and direct routes.
- [REQ-driver] Move argument parsing, workflow decisions, diagnostic reporting and publication into gilt. The installed command must run without a shell driver or delegation to the Rust compiler. Allow a documented seed launcher, runtime bindings and explicit external tools. Report missing tools and clean up failed builds without overwriting existing output.
- [REQ-dev] Make the C seed and self-hosted compiler the default for editing, rebuilding, testing and benchmarking without Rust. Cover scanner regeneration and the acceptance corpus. List required external tools per workflow. Run a self-hosted smoke check without competitors. Require a separate Rust reference check for changes to that compiler, releases and default promotion. Keep cross-language comparisons in Split.

### Command behavior and assurance

- [REQ-cli] Preserve production behavior for project initialization, discovery, formatting, lint, workspaces, edit previews and remaining public commands in the inventory except for source migration. Accept only `.gilt` source files. Reject `.proof` on direct input and during discovery, including mixed projects. Identify the path and tell users to rename it. Preserve source spans, exit status, human diagnostics, JSON and supported JSONL streams, including their final summaries.
- [REQ-domain] Match production interpretation and exhaustive file checks and tests, including finite-domain boundaries, arithmetic errors, test selection and refusal of unsupported domains. Keep named examples distinct from exhaustive results.
- [REQ-trust] Preserve project and selection scope, reviewed baselines, trusted revisions, comment policy, trusted examples and retry behavior. Reject changed protected inputs even when the candidate and its tests agree.
- [REQ-proof] Match source and modular proof obligations, including contract admission, safety and postconditions. Replay available witnesses before reporting confirmed failures. Distinguish insufficient contracts, unknown answers, timeouts and tool errors. None establishes a proof.
- [REQ-runtime] Support production imperative verification, including reviewed control flow, assertions, bounds, loop invariants and termination. Preserve runtime checks in ordinary and verified executables. Reject unsupported verification requests explicitly.
- [REQ-replay] Preserve offline certificate replay for supported obligations and fresh replay where production builds require it. Reject stale, altered or incomplete evidence. Record source proof, replay, execution and translation results separately.
- [REQ-targets] Match the production target inventory for the proposed host, including native executable and library formats, direct and toolchain backends, JavaScript and Wasm. Preserve supported calling conventions and target-specific rejections. Never silently substitute a backend.
- [REQ-validation] Keep translation validation independent of the emitter. A separately built checker may run as an external tool without a local Rust toolchain. Preserve the exact supported scope and assumptions. A required unavailable, unsupported, failed or incomplete check must block the whole publication, including multi-target builds.
- [REQ-editor] Start the language server through the installed command. Preserve initialization, document updates, error recovery, diagnostics, formatting, hover, symbols and navigation as supported by the production revision.
- [REQ-edits] Preserve cache isolation and invalidation across changes to source, dependencies, reviewed inputs, options and tools. Compare diagnostics and evidence with clean runs. Report cold build and repeated edit time and peak memory separately, together with cache hits.

### Release decision

- [REQ-release] Ship the C route's compiler first as an opt-in trial. Keep the direct rebuild independent. Allow documented alpha exceptions only for known differences outside advertised capabilities. New regressions, silent fallbacks and incorrect verification results block publication. Switch the default on a host only after all required inventory entries pass, the Rust-free development job passes, independent comparisons pass and maintainers review performance and remaining external dependencies. Missing evidence blocks promotion. Keep the prior compiler explicitly installable and rehearse rollback. Update installation guidance, capability limits and bundled command guidance with each shipped change.

## Testing Decisions

Use the installed command as the primary test boundary. Follow the existing
self-host tests: build into temporary directories, relocate the installation
and run from outside the checkout. Drive the editor through its public
protocol. Test emitted artifacts through their public interfaces. Avoid
assertions about private compiler functions or internal representations.

- Run the same reviewed fixtures against the installed stage and a pinned production binary in separate environments. Compare status, streams, diagnostics, scopes and evidence. Normalize only documented incidental differences such as temporary paths. Retain the failing command, input and both results.
- Keep expected results independent of both compilers. Extend existing scanner, project, modular proof, runtime and translation tests. Include a passing fixture, a faulty variant and a repair under identical reviewed inputs. Treat disagreements as investigations. Never regenerate expected results from the candidate.
- Exercise both seed and direct rebuilds. Remove a required archive input and verify the rebuild fails. Verify the complete archive can rebuild offline with the documented prerequisites. Ensure the test cannot find a system copy of gilt or Cargo.
- Include a function that passes all named examples and fails at a domain boundary, an edited trusted example, a broken loop invariant, an expired solver budget and a modified certificate. Assert the precise failure and the absence of published output where required.
- Execute native, JavaScript and Wasm fixtures against independent expected values. Alter a supported emitted artifact while keeping the source proof intact and require the independent checker to reject it. Test a mixed-target failure after an earlier target succeeds.
- Replay valid, broken and repaired edits through the command and language server. Compare warm and clean results, including removal of stale diagnostics. Report skipped checks separately and prevent required skips from counting as passes.

## Out of Scope

Rewriting Z3 or system toolchains, eliminating every C runtime binding, adding new deployment
targets and proving the entire compiler correct are outside this migration.
Other hosts keep their existing defaults until assessed independently.

## Further Notes

Retire the Rust reference only after full compatibility, independent regression
coverage, reproducible builds and a successful self-hosted release cycle.
Preserve the fixed revision and its verified build as a historical reference.

The bootstrap compiler already compiles itself. The standalone tools also
handle selected project workflows and modular proofs. Reuse those paths.
Matching generations demonstrate reproducibility. They cannot detect a
wrong result shared by both generations. Keep independent expected results
and translation checks throughout the migration.
