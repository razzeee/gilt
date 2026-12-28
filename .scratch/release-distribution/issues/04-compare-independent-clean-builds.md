# 04: Compare independent clean builds

**What to build:** Retain same-host checks and compare unsigned payloads across clean hosts with matching declared inputs. Locate the first differing entry and qualify reproducibility claims.

**Requirements:** REQ-reproduce

**Blocked by:** 01: Inspect a GNU/Linux release candidate

**Status:** ready-for-agent

- [ ] Compare clean same-host and independent-host builds with controlled inputs, different directories and normalized metadata.
- [ ] Inject a timestamp or content difference and identify the first mismatched entry. Separate external attestations from payload comparisons.
