# 02: Build reusable byte buffers

**What to build:** A gilt program assembles a bounded message from byte ranges and formatted numbers, seals it and writes the same contents twice to standard output.

**Blocked by:** None (can start immediately)

**Status:** ready-for-agent

**Requirements:** REQ-store, REQ-life, REQ-host

- [ ] Compare exact output for empty input, decimal zero, maximum unsigned 64-bit values and all 256 two-digit lowercase hexadecimal bytes.
- [ ] Test exact capacity, overflow, invalid ranges and allocation failure. A failed append leaves length and contents unchanged.
- [ ] Reject mutation after sealing, invalid aliases and use after release. Check cleanup on early exits and report applicable limits.
