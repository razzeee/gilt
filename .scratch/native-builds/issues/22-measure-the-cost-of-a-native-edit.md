# 22: Measure the cost of a native edit

**What to build:** In Split, compare clean, unchanged and edited runs with C on identical inputs. Record CPU, elapsed time, memory, disk and solver costs separately.

**Blocked by:** 19: Reuse unchanged native functions

**Status:** done

- [x] Split checks identical outputs before comparing C and gilt across clean, no-op and edited runs.
- [x] Receipts separate solver time, elapsed time, CPU time, memory and disk usage.
