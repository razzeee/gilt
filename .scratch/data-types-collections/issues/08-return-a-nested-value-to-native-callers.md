# 08: Return a nested value to native callers

**What to build:** Publish a versioned native layout and check tags, field widths and ownership through an independent consumer. Keep existing ABIs intact.

**Requirements:** REQ-interfaces

**Blocked by:** 03: Return a nested inventory result

**Status:** ready-for-agent

- [ ] An independent native caller consumes both nested success and error values using the documented version, layout and ownership rules.
- [ ] Reject invalid tags and out-of-range fields before exposing results. Existing scalar and tagged callers retain their layouts.
