# 30: Rebuild through gilt

**What to build:** Let a relocated compiler rebuild the next generation through the gilt driver.

**Requirements:** REQ-seed, REQ-language, REQ-driver

**Blocked by:** 03: Compare relocated stages; 05: Run samples from gilt

**Status:** done

- [x] Starting with the previous generation, rebuild via C and direct routes without an installed shell driver, Rust or Cargo.
- [x] Compare generated compiler sources, scanner tables and reproducible outputs, then run a relocated second stage.
- [x] Detect a changed table and preserve the prior installation after a failed rebuild.
