# 09: Bound nested JSON data

**What to build:** Preserve missing, null and empty values across lists and records. Reject excessive depth, size, item counts and nonfinite numbers without publishing partial data.

**Requirements:** REQ-json, REQ-limits

**Blocked by:** 08: Decode and encode a shared record

**External blockers:** data-types-collections 10: Use a bounded list of items; browser-applications 04: Decode bounded result lists

**Triage:** ready-for-agent

Set the status to `ready-for-agent` once all external blockers are done. The tracker checks local blockers separately.

**Status:** blocked

- [ ] Distinguish missing, null and empty values in lists of records and verify exact boundary sizes.
- [ ] Reject excessive depth, input bytes, item counts and unsupported nonfinite values without leaking partially constructed data.
