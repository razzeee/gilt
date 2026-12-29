# Verified package versions and documentation

## Problem Statement

A maintainer can narrow the valid inputs of a function without changing its type. A caller that relied on the previous range can then fail after a patch update. Readers also have to work out whether a documentation example describes one successful call or a promise they can rely on for every valid input. Both decisions depend on the exact package version.

## Solution

Compare the candidate's public API and contracts with the last published release. Explain the minimum semantic version bump and show a failing input when possible. Generate searchable, versioned documentation and machine-readable API data from the same verified release. Publish them together only after the release checks pass.

## User Stories

1. As a maintainer, I want to declare which modules and names I support, so that I can change private helpers freely.
2. As a maintainer, I want to preview a release without editing my project, so that I can review the proposed version.
3. As a maintainer, I want equivalent contract rewrites to qualify for a patch, so that I can clarify a promise without announcing a new capability.
4. As a maintainer, I want a new function to trigger a minor bump, so that users can tell when it became available.
5. As a maintainer, I want wider input ranges and stronger guarantees to count as additions, so that consumers can select the earliest version they need.
6. As a caller, I want a narrower precondition flagged even when the signature stays fixed, so that I can find calls that need to change.
7. As a caller, I want to see which result the new contract permits, so that I can identify assumptions I must revisit.
8. As a reviewer, I want every change listed even when one already requires a major bump, so that I can plan the full migration.
9. As a reviewer, I want to know when verification was inconclusive, so that I can distinguish missing evidence from a demonstrated break.
10. As a publisher, I want the release check to reject an insufficient bump, so that a mistake cannot reach consumers.
11. As a publisher, I want immutable release records, so that a later edit cannot change the comparison baseline.
12. As a reader, I want to search by symbol or topic, so that I can find an API without knowing its module.
13. As a reader, I want a link to the documentation for my installed version, so that I can share the exact promise I rely on.
14. As a reader, I want to switch versions on a function page, so that I can see when its behavior changed.
15. As a reader, I want links to the released source and guides, so that I can investigate details in context.
16. As a caller, I want accepted inputs and guaranteed results next to the signature, so that I can decide whether a call is valid.
17. As a caller, I want to distinguish examples from proofs, so that I know which claims cover all valid inputs.
18. As an author, I want to reuse public documentation and executable tests, so that I only maintain each example once.
19. As an author, I want a local preview and precise errors for missing prose or failed examples, so that I can fix them before publication.
20. As an agent, I want structured contracts, examples and verification scope, so that I can check API assumptions without parsing HTML.
21. As a CI maintainer, I want stable JSON diagnostics and exit statuses, so that I can enforce release policy automatically.
22. As a consumer, I want to check a major upgrade against my own project, so that I can distinguish a package break from a failure in my application.

## Implementation Decisions

### Package boundary and evidence

- [REQ-api] Extend project metadata with package identity, semantic version and explicit module and symbol exports. Resolve the public types, layouts and contract dependencies of each export. Reject unresolved, duplicate or ambiguous exports. Private changes matter only through their effect on public behavior, verification or documentation.
- [REQ-release] Start a stable package at 1.0.0. Compare later releases with the latest stable release of that package in a trusted release store. Only a confirmed empty history counts as a first release. Reject missing, mismatched, stale or altered evidence. Keep compiler calendar versions, CLI versions and artifact ABIs independent.
- [REQ-evidence] Bind each immutable release to its source, resolved inputs, public API, contract definitions, compiler version, proof scope and results, documentation and examples. Verify the candidate against its own contracts. Preserve exact baseline review as the default outside package comparison.

### Minimum version

- [REQ-shape] Removing or renaming an export, changing a caller-visible signature incompatibly or breaking a public layout requires a major bump. A new independent export requires a minor bump. Treat changes that break exhaustive callers as breaking. Report unsupported comparisons explicitly.
- [REQ-refinement] For matching signatures, prove that every previously valid input remains valid. On those inputs, prove that every result allowed by the candidate satisfies the old guarantee. Include parameter and result ranges. Interpret each contract with its own released or candidate definitions. Never substitute a changed helper into the old promise.
- [REQ-rank] A counterexample to either obligation requires a major bump. If both hold, check the reverse direction to distinguish equivalence from strict expansion. A strictly larger input domain or strictly stronger guarantee requires a minor bump. Equivalent promises qualify for a patch, including body or prose changes. Report identical release content as unchanged. The largest required bump wins across all exports.
- [REQ-uncertain] An invalid candidate fails verification. A timeout, unknown solver result or unsupported obligation leaves the affected comparison incomplete. Block automatic bump and publication while required evidence is incomplete, even if another change is breaking. Never infer a bug fix or identical runtime behavior from contract equivalence.
- [REQ-diff] Make `gilt package diff` read-only. Report the baseline, minimum next version, all changed symbols, old and new promises, locations, reasons and available witnesses. Distinguish an allowed result that violates the old guarantee from an observed execution. Provide versioned JSON and human output. A completed comparison succeeds even for a major change. Errors and incomplete comparisons exit nonzero.
- [REQ-bump] Make `gilt package bump` apply the minimum version to package metadata only. Reset lower components on a major or minor bump. Repeating the command against the same release must not increment twice. Leave files untouched on failure or unchanged content.

### Documentation

- [REQ-content] Reuse `gilt doc` module and function prose, optional guides and explicitly selected executable tests. Require a module overview and public function descriptions. Derive signatures, public types, ranges, preconditions and postconditions from the API. Keep author prose and proof claims distinct.
- [REQ-examples] Run selected examples against the candidate and compare with author-supplied expectations. Show inputs, expected results and test status separately from proof status. Report missing references and failing cases at their source. Never rewrite expected results.
- [REQ-docs] Generate portable static HTML with `gilt docs`. Support `--open` for local preview and `--check` for non-writing validation of coverage, examples and internal links. Preserve existing `gilt doc` behavior. Render author content safely and exclude private APIs from the index.
- [REQ-history] Provide stable versioned symbol links, full-text search across available package docs, guides, source links pinned to the release, introduction version and contract history. A version switch preserves the symbol or explains its absence. New releases must leave old pages intact.
- [REQ-json] Provide versioned `gilt docs --json` data with package and symbol identities, structured types and contracts, prose, source references, examples, history and proof scope. HTML and JSON must agree. Show incomplete or failed verification in previews and reserve universal claims for completed proofs over the stated domain.

### Publication and consumption

- [REQ-publish] Make `gilt package publish` recheck the trusted head, evidence, version floor and documentation before an authorized atomic publication. Reject reused versions, stale comparisons, failed checks and unauthorized writes. Publish source, API, evidence and docs together or leave the previous release intact. Start with a local release store for the full workflow.
- [REQ-consumer] In a separate opt-in check, verify the consumer against its locked dependency and then the proposed release with the same trusted consumer requirements. Report affected calls, failures and unsupported coverage. Limit success claims to the checked project and scope. Preserve the package classification and leave dependency selections unchanged.

## Testing Decisions

Use the installed self-hosted `gilt` CLI as the primary test boundary. Follow the existing installed workflows for `doc`, protected `verify --allow-compatible` and weakened guarantees. Use temporary projects and a separate trusted release store. Assert observable results, exit statuses, rendered links, JSON and published bytes. Avoid assertions about solver query text or internal data structures.

- Establish independent expected versions with small finite domains. Check every possible input and allowed result against the two contracts. Include equivalent rewrites, changed helpers, mixed changes and a body that violates its own contract.
- Publish a discount function accepting percentages through 50. Widen to 100 and expect 1.1.0. Narrow to 30 and expect 2.0.0. Validate any reported witness against both domains. Reject 1.1.1 and confirm the old release is still readable.
- Keep the candidate body fixed while weakening its result guarantee. Require a major bump even when all examples pass. Force an incomplete proof and check that no version or release changes.
- Exercise the generated site offline. Search across two packages, switch versions, follow source and guide links and compare displayed claims with JSON. Break an example, remove public prose and alter a stored baseline independently. Each failure must identify the cause.
- Verify two consumers of the same breaking release. One stays inside the new domain and one uses a removed input. Require different consumer outcomes and the same package classification.

## Out of Scope

A hosted registry, account management, dependency resolution, automatic installation, prerelease and parallel maintenance lines, contract search, and changes to compiler release policy. The first release workflow targets stable packages with supported proofs. Consumer checks require an existing resolved dependency set.

## Further Notes

Elm inspires the minimum version check. HexDocs and Elm inspire the documentation experience. The extra guarantee covers declared contracts. For example, two discount implementations can round differently while both satisfy a guarantee that the price never increases. Authors who need a specific rounding rule must declare it.
