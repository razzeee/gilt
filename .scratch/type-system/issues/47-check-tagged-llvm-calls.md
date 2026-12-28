# 47: Check tagged LLVM calls

**What to build:** Run mixed-width returns in optimized and unoptimized libraries. Detect wrong tag selection and bad sign extension.

**Requirements:** REQ-native, REQ-unions

**Blocked by:** 15: Match mixed integer payloads; 20: Run integer policies through LLVM

**Status:** ready-for-agent

- [ ] Independent library calls agree on mixed-width results before and after optimization.
- [ ] Wrong case selection and incorrect sign extension each fail an external check. Preserve existing tag conventions.
