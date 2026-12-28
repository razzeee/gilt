# 04: Reject invalid input records

**What to build:** Check encodings, arity, ranges and ordered preconditions after proof.

**Requirements:** REQ-boundary

**Blocked by:** 03: Call helpers with several arguments

**Status:** done

- [x] Distinguish clean EOF from a bad record after valid replies.
- [x] Send a valid record followed by a truncated one. Check the first reply and the documented failure status.
