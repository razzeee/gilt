# 34: Decide the Linux default

**What to build:** Let maintainers decide whether GNU/Linux x86-64 is ready for the self-hosted compiler.

**Requirements:** REQ-release, REQ-scope

**Blocked by:** 33: Trial the distribution

**Status:** in-progress

- [ ] Reconcile the pinned inventory with the release revision. Require every applicable check, follow-up, Rust-free job and independent comparison to pass.
- [ ] Demonstrate that a failure, skip or missing result blocks promotion. Record maintainer review of performance, dependencies and rollback before any switch.
- [ ] Keep the prior compiler installable, preserve other host defaults and align published guidance with the decision.

[NO SWITCH](../../../docs/linux-default.md). The production compiler remains
the default on GNU/Linux x86-64. The standalone compiler remains opt-in.
Other host defaults are unchanged.

At `91050a30`, the relocated C and direct stages each passed 640/640 shell
retirement checks. For default promotion, each route had 125 passing checks,
71 incompatible results and 400 untested cases. These historical results
cover only that revision.

[The distribution trial](33-trial-the-distribution.md) remains open. It needs
a clean host, separate Rust-free and independent comparison jobs, and a
published package with guidance. Reconcile the inventory with the release
revision and rerun both routes. Maintainers still need to review performance,
external dependencies and rollback before any switch.
