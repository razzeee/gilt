# 14: Replay Boolean certificates

**What to build:** Let reviewers check a supported Boolean proof offline.

**Requirements:** REQ-replay

**Blocked by:** 05: Run samples from gilt

**Status:** ready-for-agent

- [ ] Replay a reviewed certificate without a solver or network and report the exact obligation covered.
- [ ] Reject a stale source binding, altered step and truncated certificate. Distinguish unsupported input from success.
- [ ] Report replay separately from source proof, execution and translation checks.
