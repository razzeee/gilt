# 07: Preview workspace renames

**What to build:** Require a complete editable set and current revisions.

**Requirements:** REQ-workspace-rename

**Blocked by:** 06: Navigate imported functions; 04: Rename pure local symbols

**Status:** done

- [x] Reject collisions and flag manual contract review without editing trusted files.
- [x] Change a dependent document after preview and confirm that the stale edit cannot apply partially.

**Checks:** The merged tree at `716ac9d` passed 16 default and 18 editor-enabled navigation tests, formatting, focused Clippy and three smoke rounds. The simulated transactional client rejected the version 7 preview after the caller changed to version 8. Both buffers stayed intact. The compiler accepted the refreshed rename. Tests also checked collisions, the contract review warning and protection of a trusted file.
