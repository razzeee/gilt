# 06: Generate public API documentation

**What to build:** Use `gilt docs` to generate portable HTML, `--open` to preview it locally and `--json` to inspect the same API as structured data.
**Requirements:** REQ-content, REQ-docs, REQ-json
**Blocked by:** 01: Declare a public package API
**Status:** ready-for-agent

- [ ] Compare HTML and versioned JSON against expected package and symbol identities, source references, prose, types, ranges and contracts.
- [ ] Distinguish prose from proof claims. Show proof scope and failed or incomplete verification without claiming universal coverage.
- [ ] Render author content safely, exclude private APIs and preserve existing `gilt doc` output.
