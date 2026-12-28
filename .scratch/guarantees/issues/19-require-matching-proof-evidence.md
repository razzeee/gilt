# 19: Require matching proof evidence

**What to build:** Let a reviewer require offline replay of the exact reviewed obligation before publishing a build.

**Requirements:** REQ-executable, REQ-evidence

**Blocked by:** 12: Verify against a trusted revision; 13: Report what a build checked

**Status:** ready-for-agent

- [ ] Replay a supported obligation and report what the checker trusts. Reject a stale, substituted or incomplete certificate, including on a cache hit.
- [ ] Demonstrate a transfer obligation outside the supported fragment. Block publication when replay is required and label omitted replay in an ordinary build.
