# 04: Compare independent clean builds

**What to build:** Retain same-host checks and compare unsigned payloads across clean hosts with matching declared inputs. Locate the first differing entry and qualify reproducibility claims.

**Requirements:** REQ-reproduce

**Blocked by:** 01: Inspect a GNU/Linux release candidate; 03: Check redistribution notices

**Status:** blocked

- [ ] Compare clean same-host and independent-host builds with controlled inputs, different directories and normalized metadata.
- [x] Inject a timestamp or content difference and identify the first mismatched entry. Separate external attestations from payload comparisons.

At `6d217210`, two builds on the same host produced byte-identical unsigned
archives and identical manifests. The timestamp test identified
`bootstrap/compiler.gilt` as the first mismatch.

In the [hosted run](https://github.com/razzeee/gilt/actions/runs/52542965181)
at `4f5800e14b3d8a39b50da584ee17f653c3ee073a`, two GNU/Linux x86-64 builders
used Rust 1.101.0. The [digest check](https://github.com/razzeee/gilt/actions/runs/52542965181/job/162567182629)
passed with matching SHA-256 values:

- Archive: `3821e56a07a48505ba88f874efd5d6988d62c83879d085a3eff78824542f87ae`
- Manifest: `8d1160aeacd47146e6d4331aad5f1d8f3746f617a6f1aa62af55e7c894631846`

The package check failed because the missing-linker diagnostic differed
from the expected message. No files transferred. Reproducibility still
requires [redistribution review](03-check-redistribution-notices.md) before
transfer and a byte comparison of both hosts' unsigned archives and manifests.

At `0d55085a`, the [package run](https://github.com/razzeee/gilt/actions/runs/52552225053)
passed both builders' hash reports and the same-host comparison. It skipped
the cross-host byte comparison. The [Toolchain run](https://github.com/razzeee/gilt/actions/runs/52552188184)
also passed. Neither run qualifies the Rust-free trial package.

After ticket 03, builders may share unsigned verification artifacts publicly
with the required matching source and notices. Check the reviewed inventory
before upload, even for expiring artifacts. Compare the actual unsigned
archives and manifests byte for byte across independent clean hosts.
Matching hashes alone leave this check open. The
[release tag](../../standalone-release/spec.md) authorizes release publication
only after all required checks pass.
