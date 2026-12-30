# 15: Activate a server-rendered page

**What to build:** Enable interactive search on an existing result page without repeating the initial request or discarding early edits.

**Requirements:** REQ-resume, REQ-web, REQ-cleanup

**Blocked by:** 12: Navigate search history; 14: Serve live search results

**Status:** ready-for-agent

- [ ] Delay startup, edit the field and verify focus, selection, text and server results survive activation without a second fetch.
- [ ] Navigate back and forward, remount and submit. Confirm one request per action and no duplicate handlers.
- [ ] Mix incompatible page and client versions. Report the mismatch and keep the ordinary GET form usable.
