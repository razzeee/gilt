# 11: Explain ownership in compiler and editor

**What to build:** Document both compiler subsets and exercise original ranges in diagnostics and editor output. Run the packet example and check legacy source compatibility.

**Requirements:** REQ-targets, REQ-diagnostics

**Blocked by:** 09: Reuse packet storage safely

**Status:** ready-for-agent

- [ ] Follow the documented packet example with each advertised compiler and check both legacy and current source extensions.
- [ ] Compare compiler and editor locations for a conflicting write after multibyte text. Unsupported routes identify the operation.
