# 03: Explain unused inputs and unrestricted results

**What to build:** Explain which inputs affect a promise and whether the caller can rely on any restriction on the result.

**Requirements:** REQ-influence

**Blocked by:** 01: Show two legal balances

**Status:** ready-for-agent

- [ ] Distinguish an omitted amount, one mentioned only in a tautology and one that changes admission. Never infer irrelevance from an unfinished proof.
- [ ] Distinguish a result bounded by the balance from a completely unrestricted result across the domain.
- [ ] Demonstrate a partial contract that passes with advice by default and fails under the documented strict policy.
