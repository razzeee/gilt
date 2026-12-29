# 07: Define release trust policy

**What to build:** Specify separate decision inputs for redistribution, candidate qualification and publication. Define trusted reviewers, tag creators and workflow identities outside candidate control.
**Requirements:** REQ-review, REQ-gates, REQ-tag, REQ-attest
**Blocked by:** None
**Status:** done

- [x] Exercise local policy fixtures for a reviewed verification artifact without publication rights and a fully qualified tagged release.
- [x] Deny self-asserted approval, missing required results, stale digests and a tag offered in place of review. List external repository protections and owners still needed.

At `48c4afdd`, six policy tests and six local rehearsals passed. The fixtures
allowed a reviewed verification transfer without publication rights and a
fully qualified tagged release. They rejected self-approval, missing checks,
stale digests and a tag without review.

`docs/release-policy.md` lists the outstanding repository protections and
responsible roles. These fixtures granted no real release authorization.
