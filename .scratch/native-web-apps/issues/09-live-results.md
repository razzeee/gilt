# 09: Fetch live catalog results

**What to build:** Submit a search on either host and show loading followed by typed results from a controlled HTTP service.

**Requirements:** REQ-search, REQ-effects, REQ-order, REQ-proof, REQ-state

**Blocked by:** 02: Prove search decisions; 07: Search a local catalog

**Status:** ready-for-agent

- [ ] Declare request destinations and limits. Exercise bounded GET and JSON decoding with a replaceable loopback service. Reject unapproved destinations.
- [ ] Preserve exact large identifiers and literal text. Publish the accepted query and rows together. Clear prior rows on a valid empty response.
- [ ] Finish two searches in either order. Check that obsolete and duplicate replies cannot publish or stop a newer search. Verify the reviewed decisions govern emitted behavior.
