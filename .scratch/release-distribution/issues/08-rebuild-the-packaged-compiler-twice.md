# 08: Rebuild the packaged compiler twice

**What to build:** Exercise the C seed, successive installed stages and scanner checks without the checkout. Detect absent bootstrap inputs and undeclared tool dependencies.

**Requirements:** REQ-smoke, REQ-dependencies

**Blocked by:** 06: Install under a user-owned prefix

**Status:** ready-for-agent

- [ ] Build two successive stages from the packaged C seed and compare stage contents, permissions and regenerated scanner data.
- [ ] Omit a bootstrap input or prerequisite. Report the missing requirement without reading a source checkout.
