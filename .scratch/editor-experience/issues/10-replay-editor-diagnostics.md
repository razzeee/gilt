# 10: Replay editor diagnostics

**What to build:** Show the expression, related contract and exact concrete values.

**Requirements:** REQ-feedback

**Blocked by:** 08: Verify one unsaved revision

**Status:** done

- [x] Distinguish weak contracts and explain how saved CLI inputs differ.
- [x] Compare a maximum-width failing input and an insufficient contract with CLI results on saved files.

**Checks:** All six editor verification tests passed on `ef0f3ce` with ignored tests enabled. The saved CLI diagnostics matched both editor reports. The editor preserved `18446744073709551615` exactly, linked the insufficient contract without inventing an input and withheld replay after a same-length disk edit. `cargo fmt --check` and `git diff --check` passed. The implementer reported earlier focused Clippy and smoke passes.

**Scope:** Replay covers unprotected document proofs. Ticket 09 covers project proofs with a trusted baseline.
