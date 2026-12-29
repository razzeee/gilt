# 15: Enforce redistribution review

**What to build:** Reconcile both archives and linked components against a repository inventory of versions, grants, licenses, notices and source obligations. Authenticate human approval of its exact scope before every public transfer.
**Requirements:** REQ-review, REQ-source
**Blocked by:** 07: Define release trust policy; 14: Rebuild matching source
**Status:** ready-for-agent

- [ ] Reuse a test approval for an ordinary edit within scope. Require fresh review for dependency, component, terms or notice changes. Distinguish host prerequisites.
- [ ] Block even expiring public CI uploads on missing matching source, unresolved grants, forged review or unlisted contents. Record real human approval as an external prerequisite.
