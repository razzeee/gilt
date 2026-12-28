# 05: Rename runtime bindings

**What to build:** Rename runtime bindings.

**Requirements:** REQ-rename, REQ-runtime

**Blocked by:** 03: Navigate runtime scopes; 04: Rename pure local symbols

**Status:** done

- [x] Apply a scoped rename in nested blocks and reject collisions between an owner and a borrow.
- [x] Check a same-spelling binding outside the edited block remains unchanged after applying the rename.

**Checks:** The reported runs for `e120c97` passed 14 navigation tests by default, 16 with `editor`, all 25 runtime tests, formatting and three smoke rounds. The rename test applies version 7 edits, compares the full program and checks runtime emission. The sibling slice, string and comment stay unchanged. Collision tests reject renaming the owner to the borrow's name and vice versa.
