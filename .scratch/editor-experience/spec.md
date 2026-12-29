# Navigate, refactor and verify gilt programs in the editor

**Status:** ready-for-agent

## Problem Statement

The language server handles function navigation and rename within one document. Developers still resolve local bindings and imports manually, then switch to a terminal to interpret proof failures. A stale diagnostic or an overbroad rename is particularly costly when trusted contracts and candidate bodies live in different documents.

## Solution

Give the existing language server scope-aware navigation and safe rename across supported documents. Show verification results tied to an exact document revision, with reproducible counterexamples and clear incomplete states. Keep ordinary editing responsive while proof work runs.

## User Stories

1. As a developer, I want to jump from a parameter use to its declaration, so that I can inspect the correct binding.
2. As a maintainer, I want match payload references scoped to their arm, so that identical names in another arm stay untouched.
3. As a runtime author, I want to navigate locals, arrays and slices, so that I can follow a value through nested blocks.
4. As a module author, I want to navigate imported functions, so that I can inspect a dependency's public contract.
5. As a developer, I want rename previews that respect scope, so that I can reject a conflicting edit.
6. As a reviewer, I want protected inputs excluded from automatic edits, so that a rename cannot silently change a reviewed requirement.
7. As an editor user, I want incomplete code to retain useful diagnostics, so that a missing delimiter does not disable the rest of the file.
8. As an editor user, I want correct ranges after non-ASCII text, so that jump and replace operate on the selected symbol.
9. As a developer, I want proof feedback on demand, so that I can check an unsaved repair before committing it.
10. As a reviewer, I want the proof mode, scope and baseline shown, so that I can distinguish a type check from a verified change.
11. As a developer, I want the failing expression and counterexample, so that I can replay the reported input.
12. As a user, I want old proof results discarded, so that the editor never shows success for a newer edit.
13. As a developer, I want a missing solver to leave navigation available, so that I can keep editing offline.
14. As a workspace owner, I want bounded background work, so that opening a large project does not start thousands of solver jobs.

## Implementation Decisions

- [REQ-locals] Resolve parameters, function references, match bindings and supported local expressions by declaration identity. Offer definition, references and hover with the declared type. Respect shadowing and recovery boundaries in `.gilt` files. Report legacy source paths explicitly under the [source migration](../standalone-release/spec.md).
- [REQ-runtime] Add scope-aware navigation for imperative locals, array bindings, loop bodies and scoped byte slices. Distinguish owner and borrow. Report the supported dialect without implying availability of runtime proofs.
- [REQ-rename] Support prepare-rename and versioned edits for local symbols. Reject capture, reserved names, ambiguous resolution and invalid identifiers. Preserve formatting, comments, strings and unrelated same-spelling names. Never rewrite a trusted baseline or trusted examples automatically.
- [REQ-imports] Use the existing workspace manifest and direct-import visibility rules. Resolve definitions and references across open and on-disk modules. Invalidate affected results on edits, close, rename or manifest changes. Treat independent edition 1 sources as independent.
- [REQ-workspace-rename] Offer cross-document rename only when the full affected set is known and editable. Preview all affected uses, reject collisions and stale revisions, and identify any manual contract review needed before application.
- [REQ-ranges] Preserve original source spans through recovery and convert them to the negotiated editor position encoding, including UTF-16. Handle CRLF, multibyte text, incomplete declarations and edits without navigating to synthetic symbols.
- [REQ-proof] Provide explicit verification of a document snapshot using existing compiler semantics, proof mode and trusted project inputs. Keep fast syntax and type diagnostics available throughout. Label unprotected, checked, proved, failed, blocked, incomplete and unsupported results by scope.
- [REQ-feedback] Show the failing expression, obligation, original file, related callee or contract and exact counterexample values when concrete. Distinguish contract insufficiency from a replayable failure. Provide a reproducible CLI action for saved inputs and identify unsaved differences.
- [REQ-freshness] Track document, dependency, configuration and trusted-input identity. Cancel obsolete jobs, discard late responses, clear obsolete diagnostics and bound concurrent work. Do not execute project programs or start proofs merely because a document opened. Cleanly stop child processes on shutdown.
- [REQ-integration] Document client capabilities, setup, supported dialects and fallbacks. Exercise one real editor from navigation through repair and successful recheck. Keep the external Tree-sitter grammar in its own repository and preserve existing function navigation.

## Testing Decisions

Use an independent LSP client over the public server transport. Extend existing editor recovery, workspace invalidation and CLI diagnostic cases. Inspect returned locations, edits and published diagnostics, then apply edits to disposable fixtures and recheck with the public compiler.

1. Test repeated names in different functions, arms and blocks, including uses after a malformed declaration. Compare ranges under UTF-16, supported alternative encodings and mixed line endings.
2. Open a workspace, change an unsaved provider signature, remove an import and restore it. Compare each result with reopening the same snapshot. Reject ambiguous rename and check trusted file digests.
3. Compare proof feedback against the CLI for a passing body, a failing body, an insufficient contract and an inconclusive solver. Exercise exact maximum-width input values.
4. Delay a result while editing the source or a dependency. Deliver results out of order, cancel requests and close the workspace. Check that the newest revision alone owns visible results and that navigation still answers.
5. Run recovery tests in CI and verify the documented editor flow manually with visual evidence. Report server startup, edit latency and retained memory on a representative project.

## Out of Scope

A new editor, a replacement parser, new import syntax, arbitrary source rewrites, automatic contract changes, mandatory background proof on every keystroke and live execution of untrusted project code.

## Further Notes

Start with the production compiler's existing workspace and proof services. The language server can ship independently of the standalone compiler reaching project parity.
