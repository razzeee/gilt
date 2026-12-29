# 34: Decide the Linux default

**What to build:** Let maintainers decide whether GNU/Linux x86-64 is ready for the self-hosted compiler.

**Requirements:** REQ-release, REQ-scope

**Blocked by:** 33: Trial the distribution

**Status:** in-progress

- [ ] Reconcile the pinned inventory with the release revision. Require every applicable check, follow-up, Rust-free job and independent comparison to pass.
- [ ] Demonstrate that a failure, skip or missing result blocks promotion. Record maintainer review of performance, dependencies and rollback before any switch.
- [ ] Keep the prior compiler installable, preserve other host defaults and align published guidance with the decision.

[NO SWITCH](../../../docs/linux-default.md). The production compiler remains
the default on GNU/Linux x86-64. The standalone compiler remains opt-in.
Other host defaults are unchanged. This decision covers installed releases.
The [development workflow](../../standalone-release/spec.md) starts with
the C seed and uses the self-hosted compiler by default. Keep the full
promotion inventory fixed even when an alpha advertises fewer capabilities.

At `91050a30`, the relocated C and direct stages each passed 640/640 shell
retirement checks. For default promotion, each route had 125 passing checks,
71 incompatible results and 400 untested cases. These historical results
cover only that revision.

At `f1fd2b2d`, the release inventory matched after saving and reloading
all 758 rows. Of those, 579 were unchanged, 162 were new, 15 were revised
and 2 were superseded. At `d21c6a53`, the inventory recorded the source
digest after the GPL-3.0-only change. The release expectations and historical
comparison stayed the same. Reconcile the inventory with the exact release
revision before promotion.

The compiler sources at `f1fd2b2d` matched `6f6d379d`. On both relocated
`6f6d379d` stages, C and direct, the independent native and JavaScript
release callers returned the expected result for all 256 byte values.
The pinned JavaScript `BigInt` failures remain incompatible for promotion.
Neither the inventory check nor the byte results change any promotion status.

After the earlier `i8` failure, both relocated stages, C and direct, passed
all eight integer parameter returns at `179c49ab`. Each stage ran the
unchanged full caller against both the default and explicit-module web
builds with fixed contracts. General signed arithmetic remains unsupported.
The production and installed manifest formats still differ. These results
leave the promotion counts unchanged at 71 incompatible and 400 untested
cases per route.

At `65499f9e`, a separate local comparison of the signed trial package
found no shell retirement gaps in either the C or direct stage. Each stage
still had 71 incompatible results and 400 untested cases for promotion.
The SHA-256 of `comparisons.json` was
`1eb43f3258f76d69d54f07391edddd4a74fdd80e55492f6aabb4a50974783b62`.

[The distribution trial](33-trial-the-distribution.md) remains open. It needs
a clean host, separate Rust-free and [independent comparison](../../../docs/trial-comparison.md)
jobs at the same trial revision, and a published package with guidance.
Both stages still need independent passing
results for every applicable release check and follow-up. Maintainers must
review performance, external dependencies and rollback and record their
approval before any switch.
