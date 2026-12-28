# 08: Support 32-bit unsigned fields

**What to build:** Run and prove a u32 protocol field through calls, branches and contracts. Reject values above the maximum and report exhaustive checks as incomplete.

**Requirements:** REQ-unsigned, REQ-exhaustive, REQ-symbolic

**Blocked by:** 07: Prove unsigned arithmetic

**Status:** ready-for-agent

- [ ] The maximum u32 survives a call and a branch under both spellings. Reject 4294967296 in executable context.
- [ ] A symbolic proof covers the declared range. An exhaustive request fails as incomplete without sampling.
