# 14: Serve live search results

**What to build:** Render live catalog responses into the initial HTML while keeping simultaneous visitors' queries and results separate.

**Requirements:** REQ-server, REQ-effects, REQ-search

**Blocked by:** 09: Fetch live catalog results; 13: Serve the catalog without scripts

**Status:** ready-for-agent

- [ ] Hold two visitors' requests and finish them in reverse order. Check each response contains only the intended query and results with scripts disabled.
- [ ] Apply destination and response limits. Check useful HTTP error responses for an unavailable service, invalid data and timeouts without affecting other requests.
