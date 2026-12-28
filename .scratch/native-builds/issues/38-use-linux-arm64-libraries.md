# 38: Use Linux ARM64 libraries

**What to build:** Link a scalar ARM64 object and load a shared library from a C client. Exercise invalid arguments and full-width results.

**Blocked by:** 27: Reject invalid foreign calls safely; 31: Run a Linux ARM64 executable

**Status:** done

- [x] An ARM64 C client links the object and loads the shared library.
- [x] Both routes preserve full-width results and reject invalid arguments safely.
