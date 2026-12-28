# 16: Build direct executables

**What to build:** Let users build a Linux x86-64 executable without a C compiler or linker.

**Requirements:** REQ-targets, REQ-driver

**Blocked by:** 11: Prove a single file

**Status:** ready-for-agent

- [ ] Run a supported direct program without native build tools and compare ordinary and boundary inputs against an independent oracle.
- [ ] Verify backend identity, precondition failures and evidence for checks that did and did not run.
- [ ] Reject unsupported source without a backend switch or published artifact.
