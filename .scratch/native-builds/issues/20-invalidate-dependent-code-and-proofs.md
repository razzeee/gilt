# 20: Invalidate dependent code and proofs

**What to build:** Edit a signature, contract or callee body. Recheck affected callers, reject a newly unsafe call and verify that restoring the original source repairs the build.

**Blocked by:** 19: Reuse unchanged native functions

**Status:** done

- [x] Body, signature and contract edits invalidate affected callers and proofs.
- [x] A newly unsafe call fails and restoring the original program matches a clean build.
