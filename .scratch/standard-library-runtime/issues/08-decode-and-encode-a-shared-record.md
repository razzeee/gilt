# 08: Decode and encode a shared record

**What to build:** Run the same reviewed schema on native and browser hosts. Preserve exact integer values and deterministic encoding. Reject duplicate keys, invalid text and wrong fields by path.

**Requirements:** REQ-json, REQ-review

**Blocked by:** 04: Decode text across chunk boundaries

**External blockers:** data-types-collections 01: Construct named inventory items; browser-applications 03: Decode strict JSON records; type-system 43: Return owned native strings

**Triage:** ready-for-agent

Set the status to `ready-for-agent` once all external blockers are done. The tracker checks local blockers separately.

**Status:** ready-for-agent

- [ ] Native and browser hosts decode independently authored records and produce deterministic output with exact wide integer values.
- [ ] Reject escaped duplicate keys, invalid text, wrong fields and protected schema edits. Give the failing field path without exposing the full input.
