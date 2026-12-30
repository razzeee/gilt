# gilt

gilt is a language for agent-written software. Its compiler checks whether a
change preserves the guarantees the developer declared. Spell `gilt` in
lowercase. Use `.gilt` as the only source extension.

## Source migration

Rename every tracked `.proof` source to `.gilt`, including fixtures and
archived copies. Update active references. Stop on collisions or ambiguous
mappings. Verify the original byte hashes, contract values, expected results
and recorded measurements. Preserve signed or hash-bound records and frozen
study protocols. Document how each recorded legacy path maps to the renamed
file and verify its bytes against the original hash.

Write new evidence with `source.gilt`. Only historical evidence readers may
accept `source.proof`. Reject `.proof` source paths with an explicit error
that tells users to rename the file, including during project discovery.
Keep unrelated names such as the `verify.proof` policy unchanged.

## Local planning

For specs and tickets, use the [local file tracker](docs/development.md#local-tickets).
Saving a draft does not authorize implementation. For new specs, assign
requirement IDs and run `python3 scripts/tickets.py FEATURE --check-coverage`
before implementation. For older specs without IDs, omit `--check-coverage`
to list available work. Publish to GitHub only with explicit approval.

## What matters most

1. **Trust the requirement.** Keep trusted contracts and expected results
   independent of the candidate. Never refresh a baseline to make a check
   pass. Derive a negative case from the requirement, especially when the
   implementation and contract change together.
2. **Make failures easy to repair.** Give people and agents the same evidence.
   A diagnostic should identify the failing expression and show the input
   that exposes it when one is available.
3. **Keep the edit cycle cheap.** Measure cold builds and repeated edits
   separately. When changing a cache, compare the edited result with a clean
   run, including diagnostics. Check time and memory as well as cache hits.

## Mistakes that can hide a bug

- **Proving a weaker claim.** Preserve the verification scope of existing
  scripts. A passing example says nothing about untested inputs. A solver
  timeout or `unknown` leaves the proof incomplete.
- **Trusting the emitter to check itself.** A source proof covers the source
  contract. A backend can make the same mistake in a function and its runtime
  check. Compare executable results with an independent oracle.
- **Testing only the happy path.** For a repair, reproduce the original
  failure, check the fix and confirm that the faulty variant still fails
  under the same trusted inputs.

## Check every affected path

For parser, proof, backend or bootstrap changes, find both compiler paths
in [compiler architecture](docs/profiling.md#compiler-architecture).

| Change | What to check |
| --- | --- |
| Scalar semantics | Start with the [language reference](docs/language.md). Compare the interpreter, exhaustive checks and symbolic proofs on a small domain, including boundary values. |
| Syntax | Check parsing, formatting, diagnostics and editor support. The [Tree-sitter grammar](https://github.com/razzeee/tree-sitter-gilt) lives separately. |
| Verification | Check [contract baselines](docs/language.md#contract-baselines), [modular proofs](docs/modular-verification.md) and [edit previews](skills/gilt/SKILL.md#preview-a-body-change) where applicable. |
| CLI | Exercise single-file and project commands where both apply. Check human output, JSON, supported JSONL streams and exit status on success and failure. |
| Code generation | Check each affected target: native, JavaScript and Wasm. For unsupported inputs, check that the compiler rejects them explicitly. |
| Native runtime | Exercise ordinary and verified builds where supported. Confirm that verified executables retain runtime checks. |

## Verification

Use the [Rust-free development workflow](docs/development.md#develop-the-standalone-compiler-without-rust)
for routine changes. Run focused checks through `scripts/dev`, for example
`scripts/dev python3 -m unittest -v scripts.test_dev`. For compiler changes,
run the focused regression first, then `scripts/dev test`.

For scanner changes, edit the sources in `bootstrap/`. Regenerate stale
tables with `scripts/dev python3 bootstrap/generate.py --from-c-seed` and run
`scripts/dev python3 bootstrap/generate.py --from-c-seed --check`.

Before starting the next change, run `scripts/dev smoke`.

For script changes, run `scripts/dev doctor test`. At integration, run
the affected tests together and `scripts/dev smoke`. After final fixes,
require `scripts/dev suite full` before delivery. Only a matching full
record can replace that run. At merge, check the tree, run quick checks
and smoke, then [compare the record](docs/development.md#verify-a-change-and-merge-it)
or repeat full discovery. Keep the stricter compiler, reference and
release checks. Report skips and reasons, capture errors, missing tools,
solver timeouts and unsupported inputs.

### Reference checks

Run the separate Rust reference checks for reference compiler changes and
before release or default promotion. Run `scripts/dev doctor reference` to
check tools and storage. Use `scripts/dev COMMAND ...` to run with
the same settings. Run the focused regression first, then the full suite.
Integration tests need Z3, GCC, PCRE2 development files and Node.

```sh
scripts/dev cargo fmt --check
scripts/dev cargo clippy --locked --all-targets -- -D warnings
scripts/dev cargo test --locked -- --include-ignored
```

Check scanner generation with the rebuilt reference compiler:
`scripts/dev python3 bootstrap/generate.py PATH_TO_GILT --check`.

## Benchmarks and research

Run cross-language comparisons separately in
[Split](https://github.com/razzeee/language-benchmarks). Check self-hosted
gilt, Blood, Rust and C in three rounds with
`scripts/dev compare --stage ./stage/gilt-driver`. Verify the compiler path
and hash in the receipt before attributing results to the self-hosted
compiler. Report any failures.

Run agent or token trials only when explicitly requested.
Publish cross-language comparisons in Split.
Keep raw trial responses and local experiment files out of commits.

## Documentation and comments

- Follow the [gilt design guide](design.md) for documentation, diagrams,
  release graphics and presentations.
- Update the [bundled skill](skills/gilt/SKILL.md) when syntax, commands or
  verification behavior change. The compiler embeds it in `gilt skills`.
- Check the [user guides](site/src/content/docs/) when a documented workflow
  changes. Show a runnable example and explain what the result establishes.
- Agents must not add implementation notes or disguise them as documentation.
  Leave human comments intact. Put invariants in contracts and regression
  cases in tests. For gilt source, follow the [comment policy](skills/gilt/SKILL.md#comment-policy).
