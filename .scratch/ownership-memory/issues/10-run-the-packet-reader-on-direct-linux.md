# 10: Run the packet reader on direct Linux

**What to build:** Compare C and direct x86-64 results on the same streams. Distinguish proved fixed-buffer operations from unsupported allocation proofs and preserve outputs on failure.

**Requirements:** REQ-targets, REQ-proof

**Blocked by:** 05: Prove the packet reader's ranges; 09: Reuse packet storage safely

**Status:** ready-for-agent

- [ ] Compare emitted bytes, diagnostics and exit status on both routes for valid and invalid splits.
- [ ] Required unsupported allocation proofs fail before publication. Compare the output directory with its previous contents.
