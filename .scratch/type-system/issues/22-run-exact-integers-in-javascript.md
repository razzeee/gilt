# 22: Run exact integers in JavaScript

**What to build:** Check Number and BigInt boundaries, large intermediate products and rejection of lossy inputs through emitted modules.

**Requirements:** REQ-web

**Blocked by:** 14: Convert across integer signs and widths

**Status:** ready-for-agent

- [ ] Use Number through 32 bits and BigInt for 64-bit inputs. Reject lossy or fractional arguments.
- [ ] A 32-bit product exceeding exact Number precision must trigger the specified checked outcome without silent rounding.
