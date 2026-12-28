# 23: Enforce release evidence

**What to build:** Let reviewers require specific checks for each target before a release can publish its artifacts.

**Requirements:** REQ-executable, REQ-portability, REQ-evidence

**Blocked by:** 19: Require matching proof evidence; 20: Check the native transfer; 21: Check the JavaScript transfer; 22: Check the Wasm transfer

**Status:** ready-for-agent

- [ ] Demonstrate a release that satisfies the selected policy. Show the evidence for each target, entry point and artifact, including trust assumptions and omitted checks.
- [ ] Prevent publication after an artifact swap, missing evidence, unsupported required check or timeout. Never substitute sampled execution for required proof.
- [ ] Compare human, JSON and supported JSONL results and exit status on success and failure. Document the release decision in the review guide.
