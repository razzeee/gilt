# 03: Replay buffers over TCP

**What to build:** Prepare one message and send selected ranges repeatedly over one connection without another full copy.

**Blocked by:** 01: Send bytes over TCP; 02: Build reusable byte buffers

**Status:** ready-for-agent

**Requirements:** REQ-replay, REQ-life

- [ ] Compare repeated full passes, overlapping ranges and empty ranges against exact receiver bytes. Reject invalid ranges before writing.
- [ ] Inject short writes, disconnects and timeouts after progress. Report the accepted prefix without changing the sealed contents or resetting the deadline.
- [ ] Demonstrate successful replay under a memory budget that cannot hold a second frame.
