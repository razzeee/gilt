# 06: Navigate imported functions

**What to build:** Resolve direct providers in open and saved files.

**Requirements:** REQ-imports

**Blocked by:** 01: Navigate recovered source precisely

**Status:** done

- [x] Invalidate results on document and manifest changes and isolate edition 1 sources.
- [x] Edit a provider without saving, then close it. Check locations against the current snapshot at both steps.

**Checks:** At `7890857`, the author reported 19 passing focused tests including ignored cases, formatting and focused Clippy. The import tests check exact locations after unsaved edits and close, provider renames, manifest changes, ambiguous and transitive imports, and isolation of a nested edition 1 project. Integration passed `cargo fmt --check` and `git diff --check`. Storage limits prevented a smoke run.
