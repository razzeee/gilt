# 05: Run samples from gilt

**What to build:** Let users run named examples through a new gilt driver alongside the existing driver.

**Requirements:** REQ-driver, REQ-language

**Blocked by:** None (can start immediately)

**Status:** done

- [x] Build the driver from the previous supported stage through C and direct routes. Document any necessary intermediate generation.
- [x] Run passing and failing examples from a relocated installation with spaces in its path. Compare diagnostics and status without shell or Rust delegation.
- [x] Exercise argument and buffer boundaries, missing tools and child failures. Keep the existing driver available for commands awaiting migration.
