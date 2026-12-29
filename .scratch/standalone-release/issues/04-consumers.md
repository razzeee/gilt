# 04: Migrate external consumers

**What to build:** Inventory maintained editor, Tree-sitter and Split source associations and fixtures. Coordinate path-only changes with their owners.
**Requirements:** REQ-consumers, REQ-paths, REQ-history
**Blocked by:** None
**Status:** done

- [x] Obtain authorized revision evidence for editor recognition, parsing and current Split workload discovery. Compare source hashes and case counts.
- [x] Check that new associations omit `.proof` and frozen studies retain their original paths and results. Leave unavailable external changes open.

Local Tree-sitter revision `c869b1e4` passed five corpus cases. File
recognition accepted `.gilt` and rejected `.proof`. Local Split revision
`6b78268b` kept both source hashes and all 1,728 requests and expected
answers identical. Four tests passed. Neither revision changed frozen
study paths or results. Ticket 12 covers the existing Split manifest issue.
