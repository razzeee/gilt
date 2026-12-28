# 14: Convert across integer signs and widths

**What to build:** Reject implicit promotion, negative-to-unsigned conversions and out-of-range narrowing. Prove safe widening and locate failures in nested calls.

**Requirements:** REQ-conversions, REQ-signed, REQ-diagnostics

**Blocked by:** 08: Support 32-bit unsigned fields; 12: Extend signed range checks; 13: Narrow a packet length safely

**Status:** ready-for-agent

- [ ] Safe widening preserves the exact value. Reject implicit promotion and Boolean conversion.
- [ ] Test negative inputs and both sides of each narrowing boundary. Report the first failing conversion in nested calls.
