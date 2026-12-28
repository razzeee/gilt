# 15: Match mixed integer payloads

**What to build:** Pass new widths through Option and Result, including equal-width signed and unsigned arms. Count None once and reject case or payload substitutions.

**Requirements:** REQ-unions, REQ-exhaustive, REQ-review

**Blocked by:** 08: Support 32-bit unsigned fields; 12: Extend signed range checks

**Status:** ready-for-agent

- [ ] Equal-width signed and unsigned Result arms retain their tags and enforce distinct payload ranges.
- [ ] Option of u16 exceeds the exhaustive limit by one. Reject a changed payload order under the original review.
