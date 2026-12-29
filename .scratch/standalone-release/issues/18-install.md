# 18: Activate and roll back trials

**What to build:** Support verified extraction and versioned user prefixes. Smoke-test privately before an explicit atomic activation. Serialize switches and support rollback and selective removal.
**Requirements:** REQ-install, REQ-attest
**Blocked by:** 17: Verify release identity offline
**Status:** done

- [x] Install two versions offline without administrator rights. Confirm the default stays unchanged until selection. Switch, roll back and compare project, contract and unrelated installation digests.
- [x] Reject path escapes, unexpected links, collisions, incompatible hosts and insufficient space. Race and interrupt activations. Require one intact active version and separate incompatible caches.

At `15319892`, both offline checks passed in private directories:

```sh
unshare -Urn python3 -m unittest discover -s scripts -p test_install_trial.py
unshare -Urn python3 -m unittest discover -s scripts -p test_verify_release.py
```

The five installation tests used two fixture compilers and a local stand-in
for the GitHub CLI verification response. The six verification tests used
the GitHub CLI and ticket 17's local identity. Neither check qualifies a
release or a host.

The verifier initially rejected `--prefix` and `--activate`. Removal also
accepted a hard-linked executable. The same cases now pass, including the
required refusal. A second activation waited while the first paused before
replacing the link. Killing the first left the previous compiler runnable.
The tests also checked cache directories, project and contract hashes,
an unrelated installation and rejection of an incorrect sample count.

The Python suite ran 643 tests with 107 skips and no failures using Z3
4.16.0. After merging ticket 14 at `d9d00ca6`, the offline installation,
verification, package and source suites ran 16 tests with three skips and
no failures. This run omitted the opt-in builds.
