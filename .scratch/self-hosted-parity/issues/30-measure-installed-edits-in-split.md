# 30: Measure installed edits in Split

**What to build:** Compare clean, unchanged and edited transfer and graph builds with production routes.

**Requirements:** REQ-resources

**Blocked by:** 09: Ship the transfer workflow

**Status:** done

- [x] Check results before recording CPU, time, memory, disk and solver profiles.
- [x] Introduce a wrong edited result and confirm Split retains the failure but excludes it from timings.
- [x] Repeat the comparison with a freshly built production compiler and the corrected evidence checks. Keep the prior receipts unchanged.

Split `4d87af5c1b67badc38257cc828b03eff5c4ee7e9` checked a fresh release
and direct stage built from gilt `11c1bc3826d535635e3508d2399df2df3ffa68a3`.
Three rounds yielded 63 samples with verified compiler and output hashes.
Production direct rejected `can_transfer` during warm-up. Scratch sampling
observed no temporary bytes in its nine graph profiles. Only production
direct reported function reuse. All samples have solver timings, but the
stage measures Z3 process time and production measures `proof.solve`.
The faulty graph returned 6 instead of 7 for `0 0`. Split recorded the
failure and no timings. Both earlier receipt hashes stayed unchanged.

Split commit `45cd772`. Two rounds with the stage from `d459e50` and an
older production binary yielded 42 samples. Production direct rejected
the transfer signature. Scratch sampling saw no temporary bytes for
production direct graph builds. The faulty graph returned 6 instead of 7
and yielded no samples.
