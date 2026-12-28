# 08: Apply compatibility in project review

**What to build:** Let a reviewer opt into compatible contract changes while retaining exact comparison by default.

**Requirements:** REQ-compat, REQ-review, REQ-trust

**Blocked by:** 06: Recheck edits to shared rules; 07: Compare withdrawal contracts

**Status:** ready-for-agent

- [ ] Demonstrate an equivalent rewrite rejected by exact comparison and accepted under the explicit policy after verifying the implementation and affected callers.
- [ ] Require review for changed protected definitions, unresolved dependencies, weakening or uncertainty. Resolve each revision independently.
- [ ] Reject a failing caller or body even after a successful comparison. Confirm all outcomes leave the trusted baseline unchanged.
