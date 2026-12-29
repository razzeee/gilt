# 04: Detect behavioral compatibility changes

**What to build:** Explain how changed contracts affect the minimum version, including a witness when a previously valid call or guarantee fails.
**Requirements:** REQ-refinement, REQ-rank, REQ-uncertain, REQ-diff
**Blocked by:** 03: Detect structural API changes
**Status:** ready-for-agent

- [ ] Compare both directions against an independent finite-domain oracle. Include ranges and resolve changed helpers separately for each revision.
- [ ] Require major for lost inputs or weakened guarantees on old inputs, minor for strict compatible expansions, and patch for equivalent rewrites or body and prose edits. Distinguish unchanged content.
- [ ] Check the highest bump across mixed changes. Show old and new promises and distinguish a permitted result from an observed execution in both output formats.
- [ ] Report invalid candidates separately from timeouts, unknown results and unsupported obligations. Exit nonzero on incomplete evidence even alongside a known break.
