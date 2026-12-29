# 12: Order string keys by Unicode scalar

**What to build:** Keep distinct spellings without normalization and check scalar order against independent fixtures. Reject floating-point keys.

**Requirements:** REQ-map

**Blocked by:** 11: Index inventory by integer key

**External blockers:** type-system 40: Compare and measure labels

**Triage:** ready-for-agent

Set the status to `ready-for-agent` once all external blockers are done. The tracker checks local blockers separately.

**Status:** ready-for-agent

- [ ] Compare iteration with independently enumerated Unicode scalar order, including supplementary characters and embedded zeroes.
- [ ] Keep composed and decomposed keys distinct. Reject floating-point keys with a localized type error.
