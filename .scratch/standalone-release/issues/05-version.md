# 05: Define the compiler version

**What to build:** Make committed `VERSION` authoritative for the reference compiler and build metadata. Document preparation of the first alpha and subsequent patches.
**Requirements:** REQ-version
**Blocked by:** None
**Status:** in-progress

- [ ] Test stable and alpha forms, month rollover and a rebuild under another date. Verify unchanged edition, CLI and ABI identifiers.
- [x] Reject missing or conflicting versions, months `0`, `01` and `13`, negative patches and `alpha.0`. Use an example date only in tests.

`python3 -m unittest discover -s scripts -p test_compiler_version.py` passed
all six tests, including rejection of changes to each identifier.

The earlier
[hosted version check](https://github.com/razzeee/gilt/actions/runs/52566238844/job/162646152970)
ran `scripts/check_reference_version.py` at `33a95a95`, which differed
from `cdfd4115` only in `.github/workflows/ci.yml`. Two reference compiler
builds with different `SOURCE_DATE_EPOCH` values reported the same version.
The expanded hosted check is pending. Both builds must also match the
edition, CLI schemas and JavaScript and Wasm module ABIs from `f1f98347`
and accept `--cli-version 2 check`.
