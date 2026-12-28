# 20: Check the native transfer

**What to build:** Compare native transfer results from both compilers with independently calculated outcomes for the same inputs.

**Requirements:** REQ-executable, REQ-portability

**Blocked by:** 13: Report what a build checked; 17: Prove transfer outcomes

**External blocker:** data-types-collections 08: Return a nested value to native callers

**Status:** ready-for-agent

- [ ] Check acceptance and both balances for ordinary, rejected and full-width boundary cases. Identify the target, final artifact, entry point and any unsupported compiler combination.
- [ ] Detect a faulty native result under unchanged expectations. Document the failing input and separate sampled execution from any independent translation proof.
