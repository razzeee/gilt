# 03: Compare relocated stages

**What to build:** Let contributors check whether successive compiler generations reproduce themselves.

**Requirements:** REQ-seed

**Blocked by:** 02: Repair the Linux archive

**Status:** ready-for-agent

- [ ] Start separately from a clean checkout and the unpacked distribution with Rust and Cargo absent. Compare generated C, scanner tables and reproducible stage contents across generations for both C and direct rebuilds.
- [ ] Relocate the second stage, hide earlier stages and checkout, then prove a reviewed example.
- [ ] Show that a changed table or missing stage input fails the check.
