# 02: Navigate parameters and match bindings

**What to build:** Resolve definitions, references and typed hover by declaration across both extensions.

**Requirements:** REQ-locals

**Blocked by:** 01: Navigate recovered source precisely

**Status:** done

- [x] Keep identical names in other arms separate.
- [x] Use the same payload name in two arms and ensure references never cross the arm boundary.

**Checks:** Reviewed `9d3b1ae..1cf55e4`. The implementer reported 13 passing tests including Z3. On the shared checkout with concurrent runtime changes, all nine navigation and four editor verification tests passed including Z3. Both extensions returned separate references and types for `Err(x)` and `Ok(x)`. `cargo fmt --check` and `git diff --check` passed. Skipped smoke because `/home` failed the storage preflight.
