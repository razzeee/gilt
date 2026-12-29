# 10: Bundle standalone guidance

**What to build:** Embed version, help and `gilt skills` in the self-hosted command. Align the guides and examples with the trial capability list.
**Requirements:** REQ-guidance, REQ-version, REQ-scope
**Blocked by:** 05: Define the compiler version; 09: Diagnose unsupported requests
**Status:** done

- [x] Run all three offline after relocation without checkout, solver or development tools. Compare `--version` with `VERSION` and the reference.
- [x] Run the documented example with declared prerequisites. Fail the consistency check on stale skills, a mismatched version or an advertised unavailable command.

The original stage rejected `--version` and `skills` with `unsupported-command`.
At `31244ce5`, the relocated second stage printed help, the standalone skill
and `gilt 2026.12.0-alpha.1` in an empty working directory with an empty
`PATH`. Both version flags matched `VERSION` and the reference built with
`cargo build --offline --locked --bin gilt`.

The skill example passed one named test and verified all 256 inputs without
Z3. With the same contract and test, returning zero at 255 failed both checks.
The exhaustive report identified `n = 255`. The consistency tests rejected
stale guidance, a different version and a regenerated skill advertising `lint`.

`scripts/dev smoke` passed. All 80 bootstrap checks passed. The Python suite
ran 624 tests with 12 skips and no failures or errors. Standalone execution
passed for native, JavaScript and Wasm on Linux x86-64.
