# 12: Compare current Split workloads

**What to build:** Coordinate a current Split comparison of self-hosted gilt, Blood, Rust and GCC-built C. Record Rust gilt as a separate reference with its own compiler identity.
**Requirements:** REQ-split, REQ-budget
**Blocked by:** 04: Migrate external consumers; 06: Start development with the C seed
**Status:** in-progress

- [ ] Verify identical workloads and independent expected results before timing. Record versions, flags, budgets and idle conditions. Check frozen protocol digests and preserve old results.
- [ ] Test one breach, two independent idle breaches and a contended repeat. Suppress unsupported claims and distinguish alpha warning from stable refusal. Require external Split evidence for actual comparisons.

## Split evidence

At local Split commit `08542cb061874f43eb387ea50e49792745015f97`, 28 focused tests
passed, including 16 budget tests. Split skipped two installed-stage tests.
All 38 frozen results, including four protocols, remained unchanged.

The exploratory Split receipt has SHA-256
`e9f688c2c3097546cade50d1c3f352027dc7778095f8f5968c8ae28152c4f285`.
The clean and edited preflight checks passed. In each of three rounds, all
four languages matched the independent expected results for all 131,072
inputs. The receipt records the compiler flags, Rust 1.101.0, GCC 16.2.1
and Z3 5.5.0.

The initial probe found Blood 0.0.21. After the PATH correction, the receipt
and binary SHA-256
`f6f1c44da629d35f7fc79dfb3fe16bbc4ed8aaeaba0877659229b579e2413f40`
confirm that the comparison used Blood 0.0.26.

Independent stage provenance identifies `cdfd4115` as the self-hosted gilt
source. The checkout was at `12bf6e5c`. The stage had no standalone version.
The provenance SHA-256 is
`113285faef5a2c03d98dbea141419ad7e0e49dfe8a576d6f998092e8ea4c4a39`.
The aggregate SHA-256 for the 18 components is
`efb3dcfd223a29bb92c83458650053980138128a2c68c59dea925cb73136dd22`.

The run supports no performance claim. The host was contended, and the run
lacked a preselected budget and trusted approval of idle conditions.
The separate Rust gilt reference receipt is still missing.
