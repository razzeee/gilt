# 16: Compare clean builds

**What to build:** Compare unsigned binary and source archives from two clean builds on one host and another on an independent clean host. Bind reports to inputs and host identities.
**Requirements:** REQ-bytes, REQ-review
**Blocked by:** 14: Rebuild matching source; 07: Define release trust policy
**Status:** blocked
**Reason:** The comparison needs an authenticated build of the same candidate from an independent clean host.

- [x] Vary user and build directory. Pin toolchains, locale, timestamps and archive ordering. Compare exact bytes including headers and metadata outside signed envelopes.
- [x] Inject a timestamp and a changed file separately. Identify the first differing offset and entry or archive field. Reject reused host evidence and missing independent results.
- [x] Keep exchanges private unless the redistribution gate passes. Leave reproducibility pending without an actual independent clean build.

Two [private clean builds](../../../docs/reproduce-trial.md) of `2f890a45`
ran on one host with separate temporary directories, network namespaces and
effective UIDs 2001 and 2002. Both passed 16 solver checks. Both matched
the retained binary, manifest and source byte for byte. Their SHA-256 values:

| File | SHA-256 |
| --- | --- |
| Binary | `35f3e1ee82a55a7b2520e78434ad9f55bf369ec52bc7149a26d458d907e4d4ab` |
| Manifest | `5ac4184cd505517309f6700efc46451c621271d4cf304e5b8c5656c31210bdc8` |
| Source | `98f017f524366cf391c85b31ce19a7c035c0c1d67766b8b048b536b486d9eae2` |

The local comparison exited 1 with `clean_rebuild: passed` and
`independent_rebuild: pending`. Reusing the first build as the third
failed. In separate copies of the second build, the comparison detected
a source gzip timestamp at offset 4 and a one-byte change in `gilt` at
binary archive offset 206976 and tar offset 697857. No files were shared.

- [ ] Obtain an authenticated build from an independent clean host and
  compare all three outputs against the same candidate.
