# 14: Rebuild matching source

**What to build:** Archive the exact sources, seed, dependency sources, locks, notices and offline build instructions. Exercise the C and direct routes from both checkout and unpacked source.
**Requirements:** REQ-source, REQ-rebuild, REQ-package
**Blocked by:** 13: Package the C-built command
**Status:** done

- [x] Build two generations per route using the previous output. Compare complete stages within each route, permissions and regenerated scanner data. Match the C executable to the trial.
- [x] Relocate the second stages away from earlier builds. Check independent results and a deliberately faulty source edit. Reject missing inputs without network, Rust or system gilt.

At `b4ca7b7f`, the [offline rebuild](../../../docs/rebuild-trial.md)
used all 46 inputs from the private trial at `2f890a45`. The source
archive SHA-256 was
`98f017f524366cf391c85b31ce19a7c035c0c1d67766b8b048b536b486d9eae2`.
The trial manifest locks the inputs, including the C runtime and license.
The C route has no package manager dependencies.

Both `scripts.test_trial_source` tests passed in a network namespace
without external connectivity. The checkout and unpacked archive each
produced identical first and second stages within each route, including
permissions and scanner data. Each rebuild passed 16 solver checks. The
C stages matched the trial files. The direct builds ran without GCC,
the assembler or the linker. Neither route had Rust or gilt on `PATH`.

After removal of the seed and first stages, all four relocated stages
passed seven examples and 15 solver checks against the transfer baseline.
Changing debit to keep the original balance failed `permitted_transfer`
and produced a debit counterexample against the same baseline. Removing
the seed, runtime header, license or manifest stopped the build before
compilation. These results cover one host and grant no distribution rights.

The Python suite ran 634 tests with 109 skips and no failures after
adding Z3 to `PATH`. Setting only `GILT_Z3` left 22 failures and seven
errors in installer and self-hosted tests that look up `z3` by name.
