# 12: Rehearse publication and withdrawal

**What to build:** Publish synthetic files to a local fixture, verify downloaded assets and refuse replacement. Rehearse withdrawal and a new version. Keep release publication subject to separate authorization.

**Requirements:** REQ-publish

**Blocked by:** 02: Keep experimental material out of packages; 10: Recover from interrupted upgrades; 11: Qualify a release host

**Status:** done

- [x] Rehearse release and download verification against a local fixture with one unqualified platform omitted. Include notices, support, changes and limits.
- [x] Reject replacement of a versioned asset. Rehearse withdrawal and a new version without any public upload. Require separate authorization tied to the tested digests.

An independent rerun at `f4ccd33a` passed all six local rehearsal tests,
seven identity rejection cases and four host rejection cases. The fixture
used only synthetic files, test identities and simulated approvals. It
neither authorized nor uploaded a real release. The rehearsal needed no
distributable candidate. Tickets 03 and 04 still block release publication
under the [standalone release requirements](../../standalone-release/spec.md).
