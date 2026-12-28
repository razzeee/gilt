# 26: Handle long token streams and deep expressions

**What to build:** Cross 16,360 tokens and the old stack limit independently.

**Requirements:** REQ-capacity

**Blocked by:** None (can start immediately)

**Status:** done

- [x] Check the last expression and fail safely under a smaller budget.
- [x] Vary depth and token count independently. Reject exhaustion without truncation or changed outputs.
- [x] Remove the remaining fixed token, node and arithmetic limits in pure, samples and lower. Test exhaustion through project, single-file and runtime commands.
