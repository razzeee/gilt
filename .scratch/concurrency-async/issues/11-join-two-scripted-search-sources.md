# 11: Join two scripted search sources

**What to build:** Run both completion orders, preserve source order and retain the prior results after cancellation or failure. Reject duplicate responses after scope closure.

**Requirements:** REQ-publication, REQ-outcomes

**Blocked by:** 02: Cancel siblings on failure; 10: Prove two-source publication decisions

**Status:** ready-for-agent

- [ ] Deliver scripted responses in both orders. Publish one combined result in source order only for a complete current group.
- [ ] Cancel between replies, fail a child and deliver duplicates after closure. Preserve prior accepted results and observe both terminal outcomes.
