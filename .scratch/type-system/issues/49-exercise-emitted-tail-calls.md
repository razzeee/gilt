# 49: Exercise emitted tail calls

**What to build:** Run a bounded-stack swap with signed arguments on each supported route. Verify simultaneous updates, measure guards and explicit refusal elsewhere.

**Requirements:** REQ-recursion, REQ-native, REQ-web

**Blocked by:** 16: Run decreasing calls with new widths; 19: Build signed native calculations; 20: Run integer policies through LLVM; 21: Run integer policies directly on Linux; 22: Run exact integers in JavaScript; 23: Run exact integers in Wasm

**Status:** ready-for-agent

- [ ] Odd and even long swaps yield the expected signed values with bounded stack use on each supported route.
- [ ] Retain decrease guards, reject nondecreasing variants and report unsupported combinations before publication.
