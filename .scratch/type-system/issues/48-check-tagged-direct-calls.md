# 48: Check tagged direct calls

**What to build:** Run the packet example and mixed signed payloads on Linux x86-64. Reject malformed payloads before dispatch.

**Requirements:** REQ-native, REQ-unions

**Blocked by:** 15: Match mixed integer payloads; 21: Run integer policies directly on Linux

**Status:** ready-for-agent

- [ ] An independent consumer checks both sides of the packet boundary and mixed signed payloads on x86-64.
- [ ] Reject invalid tags and out-of-range payloads before dispatch. Preserve legacy direct interfaces.
