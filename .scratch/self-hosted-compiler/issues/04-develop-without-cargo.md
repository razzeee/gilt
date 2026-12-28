# 04: Develop without Cargo

**What to build:** Give contributors a documented edit, rebuild and acceptance test cycle without a Rust installation.

**Requirements:** REQ-dev

**Blocked by:** None (can start immediately)

**Status:** ready-for-agent

- [ ] Run a clean build, compiler edit, scanner regeneration and acceptance corpus in an isolated CI job. Document external tools per step.
- [ ] Catch a stale scanner table and a faulty compiler variant using independent expected results. Restore the original fixtures and pass.
- [ ] Keep comparisons with the Rust reference in a separate required job.
