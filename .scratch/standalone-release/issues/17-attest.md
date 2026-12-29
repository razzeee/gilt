# 17: Verify release identity offline

**What to build:** Define GitHub artifact attestation subjects and offline verification of the manifest and all bound artifacts. Use local test identities and independently provisioned trust inputs.
**Requirements:** REQ-attest, REQ-tag
**Blocked by:** 07: Define release trust policy; 13: Package the C-built command
**Status:** done

- [x] Verify a fixture bundle without network before extraction or execution. Pin publisher, repository, workflow, tag, revision, version and target. Require no long-lived CI signing key.
- [x] Reject substituted roots, wrong workflow or revision, absent evidence and altered bytes with recomputed adjacent checksums. Keep real GitHub signing and verification pending.

At `b6d191fa`, six tests passed with `gh` 2.101.0 in a network namespace
without external interfaces:

```sh
unshare -Urn python3 -m unittest discover -s scripts -p test_verify_release.py
```

The first identity test accepted the wrong publisher and target. The same
cases now fail verification. The tests also rejected a changed signature,
trust file, repository, workflow, version, revision and file bytes.
All 11 trial comparison tests passed after moving the fixtures out of
the script inventory. With Z3 4.16.0 on `PATH`, the Python suite ran
638 tests with 107 skips and no failures.

A separate local test identity covered the read-only ticket 13 archive
and manifest at `2f890a45` with a placeholder source subject. The verified
archive SHA-256 matched ticket 13. The manifest SHA-256 was
`5ac4184cd505517309f6700efc46451c621271d4cf304e5b8c5656c31210bdc8`.
Ticket 14 checks source contents. Real GitHub signing, verification and
release authorization remain pending.
