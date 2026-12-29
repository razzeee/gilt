# 33: Trial the distribution

**What to build:** Let contributors install an opt-in Linux package and return to the previous compiler.

**Requirements:** REQ-release, REQ-dev

**Blocked by:** 04: Develop without Cargo; 29: Check proof cache reuse; 32: Retire the shell driver

**Status:** in-progress

- [ ] Install the package on a clean GNU/Linux x86-64 host. Exercise the Rust-free contributor workflow and independent comparison job separately.
- [ ] Publish installation instructions, capability limits, external dependencies and bundled command guidance with the trial package.
- [x] Rehearse restoring the previous compiler without modifying projects or changing the default.

At `721117df`, the local trial used a private rehearsal key. Calling the
previous compiler by its original path left the default launcher, projects
and contracts unchanged. The trial instructions and bundled command guidance
are available locally. No trial package has been published.

The clean GNU/Linux x86-64 installation and two separate external jobs
remain outstanding. One job must exercise the Rust-free contributor workflow.
The other must run the independent comparison.
