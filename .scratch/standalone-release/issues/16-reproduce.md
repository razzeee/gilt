# 16: Compare clean builds

**What to build:** Compare unsigned binary and source archives from two clean builds on one host and another on an independent clean host. Bind reports to inputs and host identities.
**Requirements:** REQ-bytes, REQ-review
**Blocked by:** 14: Rebuild matching source; 07: Define release trust policy
**Status:** ready-for-agent

- [ ] Vary user and build directory. Pin toolchains, locale, timestamps and archive ordering. Compare exact bytes including headers and metadata outside signed envelopes.
- [ ] Inject a timestamp and a changed file separately. Identify the first differing offset and entry or archive field. Reject reused host evidence and missing independent results.
- [ ] Keep exchanges private unless the redistribution gate passes. Leave reproducibility pending without an actual independent clean build.
