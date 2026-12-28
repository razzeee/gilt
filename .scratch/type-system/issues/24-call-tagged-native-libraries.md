# 24: Call tagged native libraries

**What to build:** Exercise mixed payloads and malformed encodings through the C ABI. Preserve legacy tags and layout.

**Requirements:** REQ-native, REQ-unions

**Blocked by:** 15: Match mixed integer payloads; 19: Build signed native calculations

**Status:** ready-for-agent

- [ ] An independent C caller distinguishes identical payload bits in different cases and checks legacy layouts.
- [ ] Reject invalid tags, nonzero empty payloads and values outside the selected arm's range.
