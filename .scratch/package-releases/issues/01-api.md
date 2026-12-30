# 01: Declare a public package API

**What to build:** Let maintainers declare package identity, semantic version and exports, then inspect the resolved API through the installed self-hosted CLI.
**Requirements:** REQ-api
**Blocked by:** None
**Status:** done

- [x] Inspect a multi-module package and check public signatures, types, layouts and contract dependencies against independent expectations.
- [x] Keep private helpers out of the export list even when a contract uses them.
- [x] Diagnose invalid metadata and duplicate, ambiguous or unresolved exports at their declarations.
