# 06: Call a native library from a package

**What to build:** A trusted local package wraps a small native fixture library. A gilt consumer processes a bounded byte range and receives a typed result.

**Blocked by:** 05: Consume a local gilt package

**Status:** done

**Requirements:** REQ-native, REQ-host, REQ-life

- [x] Exercise fixed-width scalars, borrowed input and output ranges, opaque handles and status results. Check invalid lengths, short output, failed initialization and cleanup.
- [x] Reject undeclared calls, expired handles, raw pointers, arbitrary symbols, unsupported modes and calls from pure code.
- [x] Inspect review evidence for signatures, effects, adapter and library identities. Reject missing or changed dependencies before publication. Build an unrelated application without the fixture installed.
