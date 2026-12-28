# 18: Review transfer layout changes

**What to build:** Explain when a change to the public transfer result requires review even though the balance rules still hold.

**Requirements:** REQ-records, REQ-review

**Blocked by:** 08: Apply compatibility in project review; 16: Return both balances together

**External blocker:** data-types-collections 07: Review and edit public types (resolved in ca8acd7)

**Status:** ready-for-agent

- [ ] Require review for renamed or retyped fields, a changed public layout or a different nominal result type. Show the affected field and caller.
- [ ] Accept an implementation edit that preserves the interface and passes all checks. Keep the saved requirement intact in both cases.
