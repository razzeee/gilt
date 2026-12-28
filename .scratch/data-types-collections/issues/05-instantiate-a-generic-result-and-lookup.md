# 05: Instantiate a generic result and lookup

**What to build:** Run one lookup over two concrete item types using parameterized records and enums. Reject ambiguous calls and operations invalid for the declared parameters.

**Requirements:** REQ-generics

**Blocked by:** 03: Return a nested inventory result

**Status:** ready-for-agent

- [ ] Run the same explicitly parameterized lookup for two record types, including absent results.
- [ ] Reject ambiguous type arguments and an operation unsupported for a permitted argument at the original call or declaration.
