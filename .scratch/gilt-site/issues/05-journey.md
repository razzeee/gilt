# 05: Connect and test the full reader journey

**What to build:** Let a new reader follow the homepage through local reproduction, project setup and patch review without help.

**Blocked by:** 02: Give gilt a homepage; 03: Review a patch against a trusted project; 04: Find commands by task

**Status:** blocked

**Reason:** Before publication, a developer unfamiliar with gilt must identify the failing order, reproduce it and reject the weakened rule using only the guides. Revise and retest any step that needs a hint.

**Requirements:** REQ-find, REQ-links, REQ-access, REQ-site-check, REQ-reader

- [x] Group the tutorial and project setup under Start here, review and contracts under Guides, and commands under Reference. Link each step to the next.
- [x] Check Docs, Benchmarks, GitHub, search and theme controls. Follow both homepage actions, task links, README links and old bookmarks under the GitHub Pages base path.
- [x] Check keyboard access, visible focus, result labels and code scrolling on phone and desktop in both themes. Verify contrast of at least 4.5:1 for normal text and 3:1 for large text, focus indicators and meaningful graphics.
- [ ] Ask a developer unfamiliar with gilt to identify the failing order, reproduce it and reject the weakened rule using the guides alone. Revise and retest any step that needs a hint before publication.
