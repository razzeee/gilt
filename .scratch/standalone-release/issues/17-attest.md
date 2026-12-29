# 17: Verify release identity offline

**What to build:** Define GitHub artifact attestation subjects and offline verification of the manifest and all bound artifacts. Use local test identities and independently provisioned trust inputs.
**Requirements:** REQ-attest, REQ-tag
**Blocked by:** 07: Define release trust policy; 13: Package the C-built command
**Status:** ready-for-agent

- [ ] Verify a fixture bundle without network before extraction or execution. Pin publisher, repository, workflow, tag, revision, version and target. Require no long-lived CI signing key.
- [ ] Reject substituted roots, wrong workflow or revision, absent evidence and altered bytes with recomputed adjacent checksums. Keep real GitHub signing and verification pending.
