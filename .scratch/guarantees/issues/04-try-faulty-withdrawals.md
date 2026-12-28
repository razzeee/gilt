# 04: Try faulty withdrawals

**What to build:** Let reviewers try a bounded set of faulty withdrawals against fixed requirements and independent examples.

**Requirements:** REQ-alternatives

**Blocked by:** None (can start immediately)

**Status:** ready-for-agent

- [ ] Try zero, unchanged balance and an exception for amount 7. Show separate contract and example outcomes for each without modifying the reviewed inputs.
- [ ] Demonstrate an exception missed by the examples and rejected by the exact contract. Show a surviving alternative under a partial contract.
- [ ] Report the budget and incomplete attempts. Explain why no survivors cannot establish completeness.
