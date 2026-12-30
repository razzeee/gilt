# 03: Review a patch against a trusted project

**What to build:** Help readers turn the repaired checkout example into a project and decide which patches preserve the reviewed shipping rule.

**Blocked by:** 01: Reproduce the checkout failure

**Status:** ready-for-agent

**Requirements:** REQ-project, REQ-review, REQ-cli-check

- [ ] Follow the project guide in a clean directory. Initialize a project, place the function and independent examples, and inspect the manifest and protected contract snapshots.
- [ ] Confirm $49, $50 and $51 qualify for free shipping with results false, true and true respectively. Verify and commit the passing project.
- [ ] Open the review guide with prerequisites and a link to project setup. Pin the compiler independently and save the reviewed Git revision before edits.
- [ ] Show that the altered function satisfies the weakened contract in isolation. Keep the original contract and independent examples in the trusted revision.
- [ ] Run trusted verification and reviewed comment checks against the same revision for each independent patch. Check output and exit status. Reject the faulty body and weakened rule, then accept the repair without refreshing the baseline.
- [ ] Keep the search induction material available after the checkout review.
