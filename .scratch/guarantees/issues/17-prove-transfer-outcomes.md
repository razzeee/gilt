# 17: Prove transfer outcomes

**What to build:** Prove that the eligibility rule selects exactly the transfers that succeed and that both balances change together.

**Requirements:** REQ-transfer, REQ-records, REQ-trust

**Blocked by:** 05: Share a reviewed eligibility rule; 16: Return both balances together

**External blocker:** data-types-collections 04: Prove a relation between item fields

**Status:** ready-for-agent

- [ ] Require authorization, positive amount, sufficient funds and recipient capacity. Require success whenever all four hold. Otherwise return false and preserve both balances.
- [ ] Check conservation by exact differences independently of eligibility. Cover zero, a full recipient and a valid transfer with combined balances above the largest unsigned 64-bit value.
- [ ] Reject implementations that always refuse, transfer without authorization or update only one balance. Show a counterexample for each.
