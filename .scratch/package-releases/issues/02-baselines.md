# 02: Capture immutable release baselines

**What to build:** Verify a package and read back its release record from a trusted local store for later comparisons.
**Requirements:** REQ-release, REQ-evidence
**Blocked by:** 01: Declare a public package API
**Status:** ready-for-agent

- [ ] Accept 1.0.0 as the first stable release only for a confirmed empty history. Select the latest stable release for subsequent comparisons.
- [ ] Bind the record to the source, resolved inputs, API, contract definitions, compiler version, proof scope, results, documentation and examples. Reject a candidate that violates its own contract.
- [ ] Reject overwrites and missing, mismatched, stale or altered evidence. Confirm candidate edits cannot change the trusted record.
- [ ] Preserve exact review defaults, compiler calendar versions, CLI versions and artifact ABIs.
