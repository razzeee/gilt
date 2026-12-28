# 03: Return a nested inventory result

**What to build:** Compose records, enums, Option and Result. Check supported equality and reject cyclic layouts with the declaration chain.

**Requirements:** REQ-nesting

**Blocked by:** 01: Construct named inventory items; 02: Match a typed inventory error

**Status:** ready-for-agent

- [ ] Round-trip an item or typed error inside nested values. Equality respects nominal type, field values and case identity.
- [ ] Reject an unsupported comparison and a cyclic by-value layout. Name the declarations forming the cycle.
