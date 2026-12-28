# 01: Generate a scalable Split corpus

**What to build:** Check independent, chain and fan-out graphs at 10, 100, 1,000 and 5,000 functions against fixed answers.

**Requirements:** REQ-corpus

**Blocked by:** None (can start immediately)

**Status:** done

- [x] Record unsupported sizes.
- [x] Regenerate each seed twice and check digests, graph edges and the small hand-calculated answers.

Split commit `c1a899f2389aae5f8bec7852aa569c3bf097ceb7` passed all four focused tests and the four-language smoke run. The merge check repeated the three tests without native builds, including all sizes and shapes for seeds 7 and 42. Native controls covered 10 functions per shape.
