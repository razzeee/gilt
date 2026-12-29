# 04: Compare independent clean builds

**What to build:** Retain same-host checks and compare unsigned payloads across clean hosts with matching declared inputs. Locate the first differing entry and qualify reproducibility claims.

**Requirements:** REQ-reproduce

**Blocked by:** 01: Inspect a GNU/Linux release candidate

**Status:** blocked

- [ ] Compare clean same-host and independent-host builds with controlled inputs, different directories and normalized metadata.
- [x] Inject a timestamp or content difference and identify the first mismatched entry. Separate external attestations from payload comparisons.

At `6d217210`, two builds on the same host produced byte-identical unsigned
archives and identical manifests. No independent hosted comparison is available.

The timestamp test identified `bootstrap/compiler.gilt` as the first
mismatch. A reproducibility claim still requires a successful comparison
of the unsigned archives and manifests from separate clean hosted runners.
The workflow requires the grants and trusted review in ticket 03 before
it can transfer those archives.
