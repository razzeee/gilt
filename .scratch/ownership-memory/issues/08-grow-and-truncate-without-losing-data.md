# 08: Grow and truncate without losing data

**What to build:** Append, reserve and truncate under a budget that includes temporary storage. Refuse overflow or allocation failure without changing the owner, length, capacity or bytes.

**Requirements:** REQ-storage, REQ-failure

**Blocked by:** 06: Create and release a bounded buffer

**Status:** ready-for-agent

- [ ] Append across a capacity boundary, truncate and regrow. Newly visible bytes never expose discarded data.
- [ ] Force overflow and budget refusal during growth. Check length, capacity, ownership and contents before a smaller successful retry.
