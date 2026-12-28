# 37: Verify conversion boundaries across targets

**What to build:** Prove a guarded reading conversion and run it on native, JavaScript and Wasm targets. Reject nonfinite and just-outside inputs and replay a bad guard.

**Requirements:** REQ-float-conversion, REQ-float-targets, REQ-float-proof

**Blocked by:** 33: Convert readings explicitly; 34: Run native floating-point policies; 35: Run browser floating-point policies; 36: Run Wasm floating-point policies

**Status:** ready-for-agent

- [ ] Prove an admitted guarded conversion and compare boundary behavior across native, JavaScript and Wasm consumers.
- [ ] A weakened guard produces a concrete replayable witness. Check nonfinite values and the nearest invalid endpoints.
