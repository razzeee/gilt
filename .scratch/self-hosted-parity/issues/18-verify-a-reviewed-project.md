# 18: Verify a reviewed project

**What to build:** Apply formatting, lint, warning and contract gates.

**Requirements:** REQ-commands, REQ-trust, REQ-reports

**Blocked by:** 17: Select trusted project tests; 05: Read trusted snapshots without Node

**Status:** done

- [x] Reject narrower checks and exercise human, JSON and complete JSONL results across project commands.
- [x] Check a lint failure, a contract mismatch and a missing final stream summary independently. None may certify the project.
