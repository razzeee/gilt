# 10: Use a bounded list of items

**What to build:** Append, read, replace, remove and traverse in order. Check empty and invalid indices, allocation refusal and mutation through a live view.

**Requirements:** REQ-list, REQ-bounds

**Blocked by:** 05: Instantiate a generic result and lookup

**External blockers:** ownership-memory 07: Move a buffer between bindings; ownership-memory 08: Grow and truncate without losing data

**Triage:** ready-for-agent

Set the status to `ready-for-agent` once all external blockers are done. The tracker checks local blockers separately.

**Status:** ready-for-agent

- [ ] Compare empty, appended, replaced and removed items with an ordered reference sequence after every operation.
- [ ] Reject invalid indices, allocation refusal and structural mutation during a live view without changing existing items.
