# 15: Enforce redistribution review

**What to build:** Reconcile both archives and linked components against a repository inventory of versions, grants, licenses, notices and source obligations. Authenticate human approval of its exact scope before every public transfer.
**Requirements:** REQ-review, REQ-source
**Blocked by:** 07: Define release trust policy; 14: Rebuild matching source
**Status:** done

- [x] Reuse a test approval for an ordinary edit within scope. Require fresh review for dependency, component, terms or notice changes. Distinguish host prerequisites.
- [x] Block even expiring public CI uploads on missing matching source, unresolved grants, forged review or unlisted contents. Record real human approval as an external prerequisite.

At `81706f40`, all 12 review and policy tests passed. A disposable
OpenSSH key approved the [inventory](../../../docs/trial-inventory.json)
for the private trial at `2f890a45` and the matching source from ticket 14.
The inventory SHA-256 was
`5963a2eee2e8e492e18d7ccfbc07d70324c54e55be298102f174bb7b883b4696`.
The check inspected all 21 executables. It rejected a changed library
in `baseline` even with a revised manifest and matching source archive.
It also rejected an extra source entry and missing source evidence.

Synthetic candidate results exercised reuse after an ordinary edit.
Stale results, a different principal, altered scope and signed unresolved
grants failed. The Python suite ran 649 tests with 110 skips and no
failures. The focused run included the private archive case.

Real human approval and authenticated workflow evidence remain pending.
Follow the [transfer checks](../../../docs/release-policy.md#check-redistribution-of-a-c-trial)
before any public upload. No artifact was shared or signed for release.
