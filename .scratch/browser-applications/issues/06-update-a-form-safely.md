# 06: Update a form safely

**What to build:** Read and write values, disabled state, literal text and accessible status.

**Requirements:** REQ-views

**Blocked by:** 01: Round-trip browser text

**Status:** done

- [x] Preflight every target and preserve existing view operations.
- [x] Make the last target invalid and check that earlier fields still contain their previous values.
