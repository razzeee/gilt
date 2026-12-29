# 07: Use the compiler offline on a clean host

**What to build:** Run help, guidance, samples, reviewed passing and failing proofs and a native example with `.gilt` sources. Remove tools individually and check operation-specific failures.

**Requirements:** REQ-smoke, REQ-dependencies

**Blocked by:** 06: Install under a user-owned prefix

**Status:** done

- [x] Without a checkout or network, exercise version, help, samples, guidance, a passing and failing proof and a native example.
- [x] Remove each declared tool separately. Unaffected commands still run and requested operations fail without fallback or altered outputs.

The original package check used both extensions. The [trial package](../../standalone-release/spec.md)
requires a fresh clean-host run, including explicit rejection of legacy source paths.
