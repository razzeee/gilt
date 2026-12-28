# 34: Decide the Linux default

**What to build:** Let maintainers decide whether GNU/Linux x86-64 is ready for the self-hosted compiler.

**Requirements:** REQ-release, REQ-scope

**Blocked by:** 33: Trial the distribution

**Status:** ready-for-agent

- [ ] Reconcile the pinned inventory with the release revision. Require every applicable check, follow-up, Rust-free job and independent comparison to pass.
- [ ] Demonstrate that a failure, skip or missing result blocks promotion. Record maintainer review of performance, dependencies and rollback before any switch.
- [ ] Keep the prior compiler installable, preserve other host defaults and align published guidance with the decision.
