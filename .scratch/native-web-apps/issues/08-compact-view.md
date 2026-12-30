# 08: Remember compact view

**What to build:** Let a user choose compact catalog rows and restore that choice after reopening the window or reloading the page.

**Requirements:** REQ-storage, REQ-effects

**Blocked by:** 07: Search a local catalog

**Status:** done

- [x] Check the preference in an app-scoped native file and origin-scoped browser storage. Save no queries or results.
- [x] Substitute missing, corrupt and unwritable storage. Confirm default recovery, a visible write error and continued search access.
- [x] Check declared storage access and confirm the web build requires no native file service.
