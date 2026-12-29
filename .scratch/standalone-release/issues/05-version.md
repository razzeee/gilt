# 05: Define the compiler version

**What to build:** Make committed `VERSION` authoritative for the reference compiler and build metadata. Document preparation of the first alpha and subsequent patches.
**Requirements:** REQ-version
**Blocked by:** None
**Status:** done

- [x] Test stable and alpha forms, month rollover and a rebuild under another date. Verify unchanged edition, CLI and ABI identifiers.
- [x] Reject missing or conflicting versions, months `0`, `01` and `13`, negative patches and `alpha.0`. Use an example date only in tests.

`python3 -m unittest discover -s scripts -p test_compiler_version.py` passed
all six tests, including rejection of changes to each identifier.

The earlier
[hosted version check](https://github.com/razzeee/gilt/actions/runs/52566238844/job/162646152970)
ran `scripts/check_reference_version.py` at `33a95a95`, which differed
from `cdfd4115` only in `.github/workflows/ci.yml`. Two reference compiler
builds with different `SOURCE_DATE_EPOCH` values reported the same version.

The [expanded hosted check](https://github.com/razzeee/gilt/actions/runs/52574326058/job/162674356678)
passed at `1372317c`, which differed from `995976c2` only in
`.github/workflows/ci.yml`. Both builds with `SOURCE_DATE_EPOCH` values
`1796083200` and `1798761600` reported the committed `VERSION` and accepted
`--cli-version 2 check`. Both matched the identifiers from `f1f98347`:
edition 1, legacy file schema 1, CLI schema 2, `gilt-wasm-v1` and `gilt-js-v2`.
