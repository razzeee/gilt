# 10: Measure and optimize sustained throughput

**What to build:** Choose a replay method for the native client using repeatable comparisons with the existing Python sender and both native transfer paths.

**Blocked by:** 04: Transfer file-backed buffers efficiently; 09: Send PNG images entirely from gilt

**Status:** ready-for-agent

**Requirements:** REQ-evidence, REQ-transfer

- [ ] Check identical received bytes against independent expectations before comparing timings. Use the same receiver, offsets and opaque and sparse 1080p fixtures.
- [ ] Run at least five trials per variant. Report median cold preparation time separately from throughput over 20 cached passes, CPU usage and peak memory.
- [ ] Investigate any replay slowdown above 10% against the existing client. Record the selected default, fallback behavior and loopback limitations. Rerun correctness checks after tuning.
