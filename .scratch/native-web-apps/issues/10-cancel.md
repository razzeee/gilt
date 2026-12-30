# 10: Cancel and dispose searches

**What to build:** Let a user cancel or replace a search, close the window or leave the page without pending work changing a later view.

**Requirements:** REQ-cleanup, REQ-order, REQ-effects, REQ-search

**Blocked by:** 09: Fetch live catalog results

**Status:** ready-for-agent

- [ ] Cancel while loading and supersede a request on each host. Check that work stops, request resources and timers are released and accepted results survive.
- [ ] Close or unmount with work pending. Reopen or remount, deliver old successes and errors, and verify no changes and one request per new submission.
