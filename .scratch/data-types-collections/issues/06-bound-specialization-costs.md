# 06: Bound specialization costs

**What to build:** Reuse identical instantiations and report the expansion chain at the configured limit. Compare build time, emitted size and specialization counts with concrete functions.

**Requirements:** REQ-generics, REQ-tooling

**Blocked by:** 05: Instantiate a generic result and lookup

**Status:** ready-for-agent

- [ ] Repeated identical calls reuse one specialization. Record distinct instantiations, build time and artifact size against the concrete control.
- [ ] A configured expansion limit stops recursive specialization and reports the chain without publishing incomplete output.
