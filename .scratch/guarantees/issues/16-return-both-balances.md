# 16: Return both balances together

**What to build:** Return sender balance, recipient balance and acceptance as one named immutable transfer result.

**Requirements:** REQ-records

**Blocked by:** None

**External blocker:** data-types-collections 01: Construct named inventory items (resolved in f07e53a)

**Status:** ready-for-agent

- [ ] Demonstrate named construction in different orders and a field update that leaves the original intact. Check acceptance independently of balances.
- [ ] Reject missing, duplicate, unknown and mistyped fields and an unrelated record of identical shape. Identify the offending use.
