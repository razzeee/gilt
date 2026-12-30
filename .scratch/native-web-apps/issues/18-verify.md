# 18: Verify both shipped examples

**What to build:** Give reviewers a repeatable public build and interaction check for the unchanged checklist and catalog projects on Linux and the web.

**Requirements:** REQ-evidence, REQ-proof, REQ-build, REQ-checklist, REQ-search, REQ-access

**Blocked by:** 08: Remember compact view; 10: Cancel and dispose searches; 11: Recover from failed searches; 15: Activate a server-rendered page; 16: Use both apps at different scales; 17: Try the installed starter

**Status:** ready-for-agent

- [ ] Build installed examples and compare the same actions on real hosts with independently authored expectations. Include delayed requests, retry, cancellation, restart and script-free visits.
- [ ] Record visual evidence, accessible loading and error states, request counts and observed results per host. Report missing prerequisites and withhold parity claims if a host was skipped.
- [ ] Report source proofs separately from compiler, rendering, service and scheduling observations. Confirm a faulty transition fails under the original baseline.
