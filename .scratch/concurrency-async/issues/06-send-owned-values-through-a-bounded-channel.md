# 06: Send owned values through a bounded channel

**What to build:** Apply FIFO order and backpressure. Drain accepted values on close and return ownership on failed sends. Resolve close and cancellation races with a capacity-one channel.

**Requirements:** REQ-channels

**Blocked by:** 02: Cancel siblings on failure; 04: Transfer a buffer to a child

**Status:** ready-for-agent

- [ ] With capacity one, suspend the second sender and drain accepted values in order before reporting close.
- [ ] Race send, cancellation and close. A failed send returns ownership once and leaves no pending waiter.
