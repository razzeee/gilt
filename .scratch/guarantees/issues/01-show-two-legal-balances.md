# 01: Show two legal balances

**What to build:** Show a reviewer one withdrawal for which two different balances satisfy the contract, regardless of the current implementation.

**Requirements:** REQ-quality

**Blocked by:** None (can start immediately)

**Status:** ready-for-agent

- [ ] Replay both distinct, well-typed answers for the same admitted input against every postcondition. Identify the source expressions in the report.
- [ ] Replace the body with zero and then the original balance. Neither change may affect which outputs the contract permits.
- [ ] Show the withdrawal example in the guide. An exact subtraction rule must exclude the wrong answer. Report a timeout as incomplete.
