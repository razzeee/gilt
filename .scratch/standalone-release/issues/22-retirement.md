# 22: Assess promotion and retirement

**What to build:** Define separate decisions for host default promotion and eventual Rust retirement. Keep the reference workflow active while evidence is incomplete.
**Requirements:** REQ-retire, REQ-ci, REQ-bytes, REQ-host
**Blocked by:** 21: Rehearse publication and withdrawal
**Status:** ready-for-agent

- [ ] Require fresh reference and real host checks for promotion. Verify trial installation and publication alone leave defaults unchanged.
- [ ] Before retirement require full parity across supported workflows, independent regression coverage, reproducible builds and a successful actual self-hosted release cycle. Reject an alpha exception, rehearsal or missing result as a substitute.
- [ ] Pin the historical Rust revision, verified build, inputs and replay instructions. Demonstrate independent replay. Record outstanding approvals and evidence without changing defaults or removing Rust.
