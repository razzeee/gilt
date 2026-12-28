# 06: Recheck edits to shared rules

**What to build:** Ensure a reviewer sees the same decision after an edit as after a fresh verification.

**Requirements:** REQ-trust

**Blocked by:** 05: Share a reviewed eligibility rule

**Status:** done

- [x] Warm the cache, change an indirect helper or trusted revision and check review inputs before reusing a result. Compare outcomes, locations and diagnostics with a clean run.
- [x] Repair the helper and repeat with an unrelated body edit. Document which checks reran, elapsed time and memory for cold and repeated runs.

`warm_proofs_recheck_the_selected_review_before_reuse` compares each report
with a fresh verifier, excluding elapsed time and cache and solver counts.
One unoptimized run with Z3 4.16.0 gave these results. Time covers each
`prove` call. Memory is the test process's cumulative peak RSS, including
interleaved clean comparisons and excluding Z3 child processes.

| Edit | Solver queries | Cache hits | ms | Peak KiB |
| --- | ---: | ---: | ---: | ---: |
| Cold | 10 | 0 | 82.52 | 5716 |
| Repeat | 0 | 10 | 3.43 | 5784 |
| Change `positive` | 0 | 0 | 0.53 | 5808 |
| Change only the review on the original source | 0 | 0 | 0.44 | 5808 |
| Select the matching stricter review and source | 5 | 5 | 83.11 | 5824 |
| Restore the original review alone | 0 | 0 | 0.52 | 5844 |
| Repair `positive` | 0 | 10 | 3.03 | 5848 |
| Edit only the `debit` body | 1 | 9 | 20.24 | 5868 |

Each call checked types and the pinned definitions. Mismatches stopped at
`positive(amount)` before proof reuse. The stricter rule changed all five
violation queries but preserved all five admission queries. The body edit
changed only the `debit` violation query. Both independent examples ran
on every successful call.
