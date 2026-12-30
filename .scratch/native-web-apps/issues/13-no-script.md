# 13: Serve the catalog without scripts

**What to build:** Run a gilt HTTP server that serves assets and renders the shared local catalog view for direct visits and GET form submissions.

**Requirements:** REQ-server, REQ-web

**Blocked by:** 07: Search a local catalog

**Status:** ready-for-agent

- [ ] Inspect initial HTML and submit a second query with scripts disabled. Check semantic labels, results, links, styles and encoded query values.
- [ ] Check escaping in text and attributes. Confirm useful error pages and appropriate HTTP status for invalid input and missing routes.
