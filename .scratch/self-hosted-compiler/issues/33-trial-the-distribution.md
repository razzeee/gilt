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

The [hosted run](https://github.com/razzeee/gilt/actions/runs/52497134291)
for published revision `6f6d379d` failed. Z3 4.8.12 timed out, and the
multicall test reported a false diagnostic.

At `f4f48931`, all 28 Rust-free tests passed locally with Z3 4.15.4,
the exact version pinned in CI.

In the [hosted run](https://github.com/razzeee/gilt/actions/runs/52522037250)
at `450dded7`, all 28 bootstrap tests passed. The `check` job failed
because the runner lacked libcurl headers.

The local CI configuration now installs the headers. At `179c49ab`, all
35 Rust-free tests passed locally with Z3 4.15.4. No hosted run has tested
the fix. Qualification still requires separate passing hosted runs for the
Rust-free workflow and the independent comparison, a clean GNU/Linux x86-64
trial and authorization to publish the package.
