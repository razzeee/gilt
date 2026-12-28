# 15: Run the inventory application

**What to build:** Produce a sorted report after adds, adjustments and removals. Check unchanged state after unknown keys, overflow, underflow and full capacity. Measure retained storage against fixed arrays in Split.

**Requirements:** REQ-inventory, REQ-tooling

**Blocked by:** 14: Prove a bounded inventory update

**Status:** ready-for-agent

- [ ] Replay add, lookup, adjust and remove operations and compare the entire sorted report after each step.
- [ ] Unknown keys, overflow, underflow and full capacity preserve state. Record retained storage against the fixed-array control after parity checks.
