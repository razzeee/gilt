# 06: Validate transfer calls

**What to build:** Follow the public entry through a linked helper and check return state.

**Requirements:** REQ-calls, REQ-evidence

**Blocked by:** 05: Validate guarded arithmetic

**Status:** done

- [x] Catch swapped arguments or a wrong target and reject unresolved calls.
- [x] Retarget a helper call and verify that the checker rejects the changed computation or an unsupported target.
