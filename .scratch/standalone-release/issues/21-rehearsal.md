# 21: Rehearse publication and withdrawal

**What to build:** Exercise GitHub Releases locally with test attestations and a private store. Stage the tested binary, matching source, manifest, checksums, verification material and notes as one immutable release.
**Requirements:** REQ-publish, REQ-withdraw, REQ-attest, REQ-gates
**Blocked by:** 20: Gate the release tag
**Status:** ready-for-agent

- [ ] Verify downloaded bytes independently and install offline. Include scope, prerequisites, known differences and warnings. Reject incomplete sets, rebuilt substitutions and overwrites.
- [ ] Verify that every alpha has `prerelease: true` on GitHub Releases and cannot become the latest stable release. Reject an alpha with a missing or false `prerelease` flag even when it cannot become the latest stable release.
- [ ] Withdraw with reason, actor, date and digests. Preserve the audit record after forced legal or security removal. Otherwise retain warned downloads. Exclude withdrawn versions from automatic selection and require a new replacement version.
- [ ] Confirm no live signing, tag, upload or publication occurred. List outstanding human and service checks separately from rehearsal results.
