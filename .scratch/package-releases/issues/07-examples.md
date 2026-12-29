# 07: Verify documentation examples

**What to build:** Let authors select executable tests as examples and see the results alongside the documented function.
**Requirements:** REQ-examples, REQ-content, REQ-json
**Blocked by:** 06: Generate public API documentation
**Status:** ready-for-agent

- [ ] Run selected tests against the candidate and show inputs, expected results and test status in HTML and JSON.
- [ ] Identify missing references and failing examples at their source. Preserve author-supplied expectations after failure.
- [ ] Show a passing example alongside an incomplete proof without labeling the function proven.
