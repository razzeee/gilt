# 30: Prove a rounded f32 threshold

**What to build:** Prove a finite guard and rounded addition. Replay an exact failing bit pattern when the guard is removed. Keep unsupported reasoning incomplete.

**Requirements:** REQ-float-proof, REQ-symbolic

**Blocked by:** 29: Execute IEEE single-precision arithmetic

**Status:** ready-for-agent

- [ ] Prove a finite guarded threshold respecting rounding at 2²⁴. Removing the guard exposes a replayable nonfinite input.
- [ ] Report precision and bits. Unsupported expressions, timeout and unknown answers never establish proof.
