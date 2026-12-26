# Working on gilt

Spell `gilt` in lowercase. Use `.gilt` for new examples and preserve `.proof`
compatibility.

- Agents must not add implementation notes or disguise them as documentation.
  Leave existing human comments intact. Put invariants in contracts and
  regression cases in tests. For changes to gilt source, follow the comment
  policy in [the bundled skill](skills/gilt/SKILL.md#comment-policy).
- When changing syntax, commands or verification behavior, update
  [the bundled skill](skills/gilt/SKILL.md). The compiler embeds it in
  `gilt skills`. For scalar semantics, consult [the language reference](docs/language.md).
- Keep trusted contracts independent of the candidate. Never refresh a
  baseline to make a failing check pass. Add a negative case derived from the
  requirement, especially when the implementation and contract changed together.
- For CLI changes, test the human output, JSON and exit status on success and
  failure. Preserve existing scripts' verification scope. Report skipped checks,
  solver timeouts and unsupported inputs explicitly.
- For backend changes, compare executable results with an independent oracle.
  A source proof covers the source contract. It cannot certify emitted code.
- After scanner changes, run `python3 bootstrap/generate.py PATH_TO_GILT --check`
  with the rebuilt compiler. Edit the sources in `bootstrap/` and regenerate
  stale tables. The Tree-sitter grammar lives in `razzeee/tree-sitter-gilt`.
- Run `cargo fmt --check`, `cargo clippy --locked --all-targets -- -D warnings`
  and `cargo test --locked -- --include-ignored` for compiler changes. The
  integration tests need Z3, GCC, PCRE2 development files and Node. For script
  changes run `python3 -m unittest discover -s scripts -p 'test_*.py'`.
- Keep raw trial responses and local experiment files out of commits. Preserve
  frozen study protocols. Publish cross-language comparisons in
  `razzeee/language-benchmarks`.
- After each change, run Split's basic benchmark before starting the next
  change. Put the current release build of `gilt` on `PATH`. In the
  `razzeee/language-benchmarks` checkout, run
  `python3 bench.py "$(mktemp -d)/policy.json" --tasks publish --languages gilt blood rust c --rounds 3`.
  Check output parity and report missing tools or failures. Skip agent and
  token trials unless explicitly requested.
