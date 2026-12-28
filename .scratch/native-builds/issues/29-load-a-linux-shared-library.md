# 29: Load a Linux shared library

**What to build:** Produce a position-independent shared object, load its public symbols and call it from an independent host. Check the exported ABI version.

**Blocked by:** 27: Reject invalid foreign calls safely

**Status:** done

- [x] A separate host loads the shared object and resolves the public ABI version and functions.
- [x] Valid calls match independent results and invalid calls leave the host usable.
