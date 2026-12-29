# 10: Check documentation before release

**What to build:** Give authors a non-writing `gilt docs --check` command that reports documentation failures before publication.
**Requirements:** REQ-docs, REQ-content, REQ-examples
**Blocked by:** 07: Verify documentation examples; 08: Add documentation search and guides
**Status:** ready-for-agent

- [ ] Accept complete module overviews and public function descriptions with valid links and passing examples.
- [ ] Independently remove prose, break a guide link and fail an example. Check the source location, reason and nonzero exit status for each.
- [ ] Confirm success and failure leave the project and any existing documentation output unchanged.
