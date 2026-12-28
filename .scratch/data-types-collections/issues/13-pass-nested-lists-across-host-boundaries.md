# 13: Pass nested lists across host boundaries

**What to build:** Validate lengths and nested storage limits before exposing decoded items. Exercise cleanup after partial construction and refusal across supported hosts.

**Requirements:** REQ-bounds, REQ-interfaces

**Blocked by:** 10: Use a bounded list of items

**Status:** ready-for-agent

- [ ] An independent host consumes a nested list within the declared item, byte and ownership limits.
- [ ] Reject invalid lengths and fail construction partway through. No partial values escape and all temporary storage is released.
