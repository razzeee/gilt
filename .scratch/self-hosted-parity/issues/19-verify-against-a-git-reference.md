# 19: Verify against a Git reference

**What to build:** Detect substituted manifests, contracts and examples.

**Requirements:** REQ-trust, REQ-tools

**Blocked by:** 18: Verify a reviewed project

**Status:** done

- [x] Require Git only when the user requests reference checks.
- [x] Change the manifest in the working tree and compare with the pinned reference. Run unrelated operations without Git installed.
