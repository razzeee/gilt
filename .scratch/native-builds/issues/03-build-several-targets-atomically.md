# 03: Build several targets atomically

**What to build:** Repeat --target or select all. Deduplicate aliases, report the full selection, preserve web views and publish nothing if one target fails. Keep both temporarily.

**Blocked by:** 02: Select a target and output kind

**Status:** done

- [x] Repeated targets and aliases produce each requested artifact once, including web views.
- [x] `all` reports its expansion and a failed target leaves no partial output.
- [x] Existing `both` builds still pass during migration.
