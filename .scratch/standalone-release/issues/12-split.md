# 12: Compare current Split workloads

**What to build:** Coordinate a current Split comparison of self-hosted gilt, Blood, Rust and GCC-built C. Record Rust gilt as a separate reference with its own compiler identity.
**Requirements:** REQ-split, REQ-budget
**Blocked by:** 04: Migrate external consumers; 06: Start development with the C seed
**Status:** in-progress

- [ ] Verify identical workloads and independent expected results before timing. Record versions, flags, budgets and idle conditions. Check frozen protocol digests and preserve old results.
- [x] Test one breach, two independent idle breaches and a contended repeat. Suppress unsupported claims and distinguish alpha warning from stable refusal. Require external Split evidence for actual comparisons.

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

The initial probe found Blood 0.0.21. After the PATH correction, the
exploratory receipt recorded Blood 0.0.26. A separate check gave the binary
SHA-256 `f6f1c44da629d35f7fc79dfb3fe16bbc4ed8aaeaba0877659229b579e2413f40`.
The receipt lacked an execution trace, so it could not establish which
binary ran.

Independent stage provenance identifies `cdfd4115` as the self-hosted gilt
source. The checkout was at `12bf6e5c`. The stage had no standalone version.
The provenance SHA-256 is
`113285faef5a2c03d98dbea141419ad7e0e49dfe8a576d6f998092e8ea4c4a39`.
The aggregate SHA-256 for the 18 components is
`efb3dcfd223a29bb92c83458650053980138128a2c68c59dea925cb73136dd22`.

Split commit `2a882a917f73a561d77cc15be1938b8c9a306c26` repeated the comparison
with the same sources and checkout. The new receipt has SHA-256
`6f86b9b69cc9ed2d1c7a4352c8d5582c65af20e6fe5877d510af7e08c3a529ca`.
It records explicit executable paths and hashes for Blood 0.0.26,
rustc 1.101.0, GCC 16.2.1, Clang 21.1.8 and Z3 5.5.0. Independent checks
verified all five paths and hashes, the four runner hashes, the sources,
the commands and the sample summaries. An independent oracle reproduced
all 131,072 inputs and expected results. Self-hosted gilt, Blood, Rust and
GCC-built C matched every result in each of three rounds.

The 16 Split budget tests covered a single breach and a contended repeat.
Neither confirmed a breach. Two independent idle breaches triggered an
alpha warning and blocked stable release. Neither channel allowed claims.

Both comparisons ran on a contended host without a preselected budget or
trusted approval of idle conditions. For the new receipt, both alpha and
stable returned `status=inconclusive`, `action=block` and `claims=false`.
Neither comparison supports a performance claim.
The separate Rust gilt reference receipt is still missing.
