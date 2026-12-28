# 09: Call verified functions

**What to build:** Pass several scalar arguments and return values across direct calls. Preserve native entry order and reject callers that violate a precondition.

**Blocked by:** 05: Run a direct Linux x86-64 executable

**Status:** done

- [x] Multiple scalar arguments and return values survive nested calls in the documented entry order.
- [x] A caller violating a precondition fails verification with a reproducing input.
