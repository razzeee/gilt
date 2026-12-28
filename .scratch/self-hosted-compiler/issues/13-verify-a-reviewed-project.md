# 13: Verify a reviewed project

**What to build:** Let reviewers verify the whole project or an explicit selection against trusted inputs.

**Requirements:** REQ-trust, REQ-cli, REQ-driver

**Blocked by:** 06: Format a file; 07: Check a new project; 08: Run selected tests; 11: Prove a single file

**Status:** ready-for-agent

- [ ] Compare scope, file list, lint, formatting, comment policy and final summaries for both scopes.
- [ ] Change the manifest, protected contracts and trusted examples separately under a pinned revision. Reject each even when candidate tests agree.
- [ ] Confirm a missing trusted revision and failed proof cannot pass. Restore reviewed inputs and verify the repair.
