# 24: Verify assignments

**What to build:** Let users verify imperative arithmetic and assertions against reviewed control flow.

**Requirements:** REQ-runtime

**Blocked by:** 23: Run imperative programs

**Status:** done

- [x] Prove a valid assignment repair and run the binary. Exercise retained runtime checks in ordinary and verified builds.
- [x] Reject overflow, a false assertion and a changed control-flow decision under the original baseline.
- [x] Reject unsupported verification requests without publishing an unchecked substitute.
