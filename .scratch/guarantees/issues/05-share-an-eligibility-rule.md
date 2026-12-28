# 05: Share a reviewed eligibility rule

**What to build:** Define one pure eligibility predicate for two contracts and keep its meaning fixed during implementation repairs.

**Requirements:** REQ-spec, REQ-trust

**Blocked by:** None (can start immediately)

**Status:** ready-for-agent

- [ ] Demonstrate both contracts using the same reviewed predicate. Pin its resolved names, types and direct and indirect definitions from the trusted revision.
- [ ] Reject a changed helper, substituted binding, missing definition or cycle at the relevant use. Allow an unrelated body edit.
- [ ] Keep an independent unauthorized transfer check that catches a faulty eligibility rule.
