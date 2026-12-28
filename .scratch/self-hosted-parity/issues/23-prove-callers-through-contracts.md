# 23: Prove callers through contracts

**What to build:** Accept a modular caller only after callee proof, call safety and concrete admission.

**Requirements:** REQ-modular

**Blocked by:** 03: Call helpers with several arguments

**Status:** done

- [x] Block failed callees even on cache hits. Keep inline proof as default.
- [x] Make the callee inadmissible after caching a passing caller. The caller must stay blocked.

The installed C stage and the second direct rebuild passed the modular
cases against production. A body edit reused four of six queries. With
the same reviewed source, a second edit made the helper's precondition
impossible. The stage stopped at admission and reported the same failure
as a clean run. The two direct rebuilds matched. Storage limits blocked
the full suite and Split smoke run. Ticket 24 covers failure classification.
