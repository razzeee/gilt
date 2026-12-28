# 33: Trial the distribution

**What to build:** Let contributors install an opt-in Linux package and return to the previous compiler.

**Requirements:** REQ-release, REQ-dev

**Blocked by:** 04: Develop without Cargo; 29: Check proof cache reuse; 32: Retire the shell driver

**Status:** ready-for-agent

- [ ] Install the package on a clean GNU/Linux x86-64 host. Exercise the Rust-free contributor workflow and independent comparison job separately.
- [ ] Publish installation instructions, capability limits, external dependencies and bundled command guidance with the trial package.
- [ ] Rehearse restoring the previous compiler without modifying projects or changing the default.
