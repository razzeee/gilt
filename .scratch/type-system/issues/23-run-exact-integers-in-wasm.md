# 23: Run exact integers in Wasm

**What to build:** Check signed and unsigned carriers, narrow bounds and conversions with an independent host. Reject invalid values before host coercion.

**Requirements:** REQ-web

**Blocked by:** 14: Convert across integer signs and widths

**Status:** ready-for-agent

- [ ] An independent Wasm host checks high-bit inputs, signed narrow results and exact 64-bit values.
- [ ] Reject invalid external numbers before coercion and distinguish them from valid raw carrier bits.
