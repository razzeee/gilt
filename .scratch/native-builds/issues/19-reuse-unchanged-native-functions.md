# 19: Reuse unchanged native functions

**What to build:** Change one independent function and observe reuse through profiling. Compare the edited executable, diagnostics and exit status with a clean build.

**Blocked by:** 09: Call verified functions

**Status:** done

- [x] Profiling shows reuse for unchanged functions after an independent body edit.
- [x] Edited and clean builds agree on output, diagnostics and exit status.
