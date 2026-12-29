# 12: Rehearse publication and withdrawal

**What to build:** Publish tested bytes to a local fixture, verify downloaded assets and refuse replacement. Rehearse withdrawal and a new version. Keep public upload gated on separate explicit authorization.

**Requirements:** REQ-publish

**Blocked by:** 02: Keep experimental material out of packages; 03: Check redistribution notices; 04: Compare independent clean builds; 10: Recover from interrupted upgrades; 11: Qualify a release host

**Status:** blocked

- [x] Rehearse release and download verification against a local fixture with one unqualified platform omitted. Include notices, support, changes and limits.
- [x] Reject replacement of a versioned asset. Rehearse withdrawal and a new version without any public upload. Require separate authorization tied to the tested digests.

An independent rerun at `f4ccd33a` passed all six local rehearsal tests,
seven identity rejection cases and four host rejection cases. The fixture
used only synthetic files, test identities and simulated approvals. It
neither authorized nor uploaded a real release. Tickets 03 and 04 still
block closure.
