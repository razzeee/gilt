# 07: Use the compiler offline on a clean host

**What to build:** Run help, guidance, samples, reviewed passing and failing proofs and a native example with both source extensions. Remove tools individually and check operation-specific failures.

**Requirements:** REQ-smoke, REQ-dependencies

**Blocked by:** 06: Install under a user-owned prefix

**Status:** ready-for-agent

- [ ] Without a checkout or network, exercise version, help, samples, guidance, a passing and failing proof and a native example using both extensions.
- [ ] Remove each declared tool separately. Unaffected commands still run and requested operations fail without fallback or altered outputs.
