# 02: Repair the Linux archive

**What to build:** Let a user unpack the Linux archive and build a compiler offline without Rust.

**Requirements:** REQ-seed

**Blocked by:** None (can start immediately)

**Status:** ready-for-agent

- [ ] Reproduce the missing response and report sources, then include all bootstrap inputs in the archive.
- [ ] Bootstrap outside the checkout with only documented tools available and prove the bundled union example.
- [ ] Remove a required source and confirm bootstrap fails without borrowing a system installation.
