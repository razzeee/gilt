# 03: Report partial byte transfers

**What to build:** Read and write bounded standard streams with typed outcomes for EOF, interruption, zero progress and host errors. Preserve byte counts and legacy line behavior.

**Requirements:** REQ-errors, REQ-streams

**Blocked by:** 01: Import a versioned output service

**External blockers:** data-types-collections 02: Match a typed inventory error

**Triage:** ready-for-agent

Set the status to `ready-for-agent` once all external blockers are done. The tracker checks local blockers separately.

**Status:** ready-for-agent

- [ ] Force short reads and writes, flush, interruption and zero progress on standard streams. Report byte counts and stable error categories.
- [ ] Distinguish empty input, clean EOF and a failed read without exposing payloads. Retain existing line and raw byte behavior.
