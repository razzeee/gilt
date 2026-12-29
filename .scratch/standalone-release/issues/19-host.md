# 19: Qualify the trial host

**What to build:** Record clean native GNU/Linux x86-64 results for the exact private candidate at the declared runtime floor. Bind the host report to independently checked package and rebuild identities.
**Requirements:** REQ-host, REQ-scope, REQ-rebuild
**Blocked by:** 18: Activate and roll back trials; 14: Rebuild matching source
**Status:** blocked
**Reason:** The trial needs a clean native GNU/Linux x86-64 run on glibc 2.38. The tested host ran glibc 2.44.

- [ ] Without checkout or caches, exercise offline guidance, reviewed examples, a passing proof, a known counterexample and native execution with independent expected results. Exercise installed rebuilds.
- [ ] Remove each required tool separately and verify unaffected commands. Refuse qualification for stale digests, unavailable hosts, cross-builds, emulation or translation. Require real host evidence.

The private trial at `2f890a45` remains **unqualified**. The native
GNU/Linux x86-64 host ran glibc 2.44. The manifest requires a test on
glibc 2.38. Repeat the check on a clean native host at that floor before
closing this ticket.

The command below records the historical inputs. A new package needs
fresh manifest, source and stage digests and its own native floor run.

Use the [package](13-package.md) and [matching source](14-source.md)
with their independently verified digests. The offline source rebuild
produced the same stage hashes in two generations per route. Keep those
hashes separate from the installed compiler's results.

```sh
unshare -Urn python3 scripts/trial_host.py "$trial" "$source" --mode native --clean \
  --manifest-sha256 5ac4184cd505517309f6700efc46451c621271d4cf304e5b8c5656c31210bdc8 \
  --source-sha256 98f017f524366cf391c85b31ce19a7c035c0c1d67766b8b048b536b486d9eae2 \
  --c-sha256 d1f89ad5e53cd47f648b79970aa36dacaec58656e86a117e6afb10067d0b31c8 \
  --direct-sha256 5a3ea0145db831a540f80d9e26b934c09b0a693d7d5d17b7b9108ba7a31df864
```

The operator must confirm native execution and a clean environment.
`--mode unavailable`, `cross-built`, `emulated` and `translated` record
the reason for missing native evidence and exit 1 without execution.
The runner measures glibc and refuses external network interfaces.
It needs user, network and mount namespaces to hide the system hash
tool in a private mount and keep the run offline.

On glibc 2.44, the installed guide matched the reviewed input. Seven
transfer examples, two eligibility examples and 15 solver checks passed.
The C and direct executables returned `0, 0, 1, 1` for `0`, `4294967296`,
`4294967297` and `18446744073709551615`. Changing the threshold by one
produced the expected counterexample at `4294967296` against the same
baseline. Both installed rebuilds passed 16 scanner checks and matched
the independent stage hashes.

Removing `as`, `gcc`, `ld`, `sed`, `sha256sum` and `z3` separately
stopped the affected command. Transfer examples still passed each time.
The direct executable also ran without each of the C build tools.

All four host tests passed outside the checkout with an empty home
directory and no external network. The runner rejected changes to the
package, manifest, source and source lock. Changing one digit of the
expected C stage hash produced a rebuild mismatch. Restoring it let
both rebuilds pass. The report still returned `qualified: false` and
exit 1 because the host ran glibc 2.44.
