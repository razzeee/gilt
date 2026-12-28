# 12: Verify against a trusted revision

**What to build:** Run the full review policy for a project or a file with explicit trusted inputs.

**Requirements:** REQ-scope, REQ-trust, REQ-evidence

**Blocked by:** 10: Run examples at either scope; 11: Prove a file or project

**Status:** ready-for-agent

- [ ] Document a passing review with trusted inputs, formatting, types, configured lint, both kinds of examples and declared proofs. Show skipped work and selected scope.
- [ ] Fail a protected file review without explicit trusted inputs. Reject a patch that changes both the implementation and the reviewed promise.
- [ ] Match required failures and exit status across human, JSON and supported JSONL output.
