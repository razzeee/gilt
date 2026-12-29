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

At `65499f9e`, the local archive matched [the `ae23e8ff` archive](../../release-distribution/issues/03-check-redistribution-notices.md).
The new manifest had SHA-256
`ae928e212a5154cc93283fe4639ffb59db5d27e2a77b34670c783ce346422da1`.
The native trial used a disposable signing key and passed all seven checks,
including rollback. The host reported `clean=false`, so the trial did not
qualify as a clean installation.

The [Toolchain run](https://github.com/razzeee/gilt/actions/runs/52540053542)
passed all 35 Rust-free tests at `cf67991c`. At `4f5800e1`, the
[package builders](../../release-distribution/issues/04-compare-independent-clean-builds.md)
agreed on both digests, but the package check failed before transfer.

The exact trial revision still needs a clean GNU/Linux x86-64 installation
and separate passing hosted jobs for the Rust-free workflow and the
[independent comparison](../../../docs/trial-comparison.md) of both installed
stages.

At `0d55085a`, [Toolchain](https://github.com/razzeee/gilt/actions/runs/52552188184)
passed. The [package checks](../../release-distribution/issues/04-compare-independent-clean-builds.md)
passed both hash reports and the same-host comparison but skipped the
cross-host byte comparison. Neither run qualifies the Rust-free package.
Apply the [inventory review](../../release-distribution/issues/03-check-redistribution-notices.md)
before public verification uploads. Release publication also requires the
protected tag and all [standalone release checks](../../standalone-release/spec.md).
