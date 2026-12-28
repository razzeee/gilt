# 07: Review and edit public types

**What to build:** Reject changed fields, case tags, bounds or type arguments under a fixed review. Compare clean and edited callers. Check formatting, navigation and safe rename.

**Requirements:** REQ-review, REQ-tooling

**Blocked by:** 04: Prove a relation between item fields; 05: Instantiate a generic result and lookup

**Status:** ready-for-agent

- [ ] Change public field order, a tag, a bound and a type argument separately under the original review. Each incompatible change fails.
- [ ] Compare edited and clean caller diagnostics. Format twice and apply a scoped rename without changing trusted inputs.
