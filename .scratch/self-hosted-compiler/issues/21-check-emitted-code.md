# 21: Check emitted code

**What to build:** Let a reviewer require independent validation of a direct executable before publication.

**Requirements:** REQ-validation

**Blocked by:** 16: Build direct executables

**Status:** ready-for-agent

- [ ] Run a checker independent of the emitter without a local Rust toolchain. Record its scope and assumptions.
- [ ] Alter a supported instruction under an unchanged source proof and require rejection.
- [ ] Block publication if required validation fails, lacks support, times out or is unavailable.
