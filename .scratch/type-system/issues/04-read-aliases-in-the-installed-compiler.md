# 04: Read aliases in the installed compiler

**What to build:** Run the same reviewed examples on both compilers. Check scanner regeneration, original spans and rejection of boolean as a type.

**Requirements:** REQ-standalone, REQ-spellings, REQ-context

**Blocked by:** 01: Accept integer aliases

**Status:** done

- [x] The installed stage and production compiler accept the same alias fixture under its original snapshot.
- [x] A bad alias points to the original span. Scanner regeneration and both bootstrap routes still pass.
