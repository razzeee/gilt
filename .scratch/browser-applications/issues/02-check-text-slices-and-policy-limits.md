# 02: Check text slices and policy limits

**What to build:** Count and slice by Unicode scalar, report range errors and prove a length decision.

**Requirements:** REQ-text, REQ-text-policy

**Blocked by:** 01: Round-trip browser text

**Status:** ready-for-agent

- [ ] Locate unsupported string proofs in source.
- [ ] Check a supplementary character counts as one scalar. Reject a slice past the end without a partial result.
