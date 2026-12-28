# 02: Compare project edits with clean builds

**What to build:** Replay warm, leaf, fan-out, contract, signature and restoration steps.

**Requirements:** REQ-edits, REQ-parity

**Blocked by:** 01: Generate a scalable Split corpus

**Status:** done

- [x] Catch an unsafe call, stale diagnostics and incorrect publication.
- [x] Force two routes to reuse the same stale output. The independent clean comparison must reject it.

The implementer reported that Split commit `c11256ea8978d059e119acc2ec3b69e896b5d213` passed all 10 focused tests and the four-language smoke run. The merge check repeated four tests without native builds. Native replay covered 10 functions per shape.
