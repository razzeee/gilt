# 08: Reject legacy source paths

**What to build:** Audit all tracked source mappings and enforce `.gilt` in both compiler paths, including manifests, discovery and explicit file commands. Align contributor and user guidance.
**Requirements:** REQ-paths, REQ-reject, REQ-history
**Blocked by:** 01: Rename maintained programs; 02: Rename bootstrap inputs; 03: Resolve historical evidence; 04: Migrate external consumers
**Status:** done

- [x] Compare the complete tracked inventory to the original revision. Confirm no tracked legacy source remains and migrated programs retain their verification scope.
- [x] Exercise explicit, legacy-only and mixed discovery with a failing `.proof` program. Require nonzero status, the path and rename advice in human and supported structured output before any partial success.
- [x] Check `verify.proof`, historical reads and `.gilt` projects still work. Remove dual-extension guidance and offer no migration command.

At `bc846d69`, all 18 renamed `.gilt` files matched the SHA-256 hashes of
their `.proof` originals at `c5db3668`. No tracked `.proof` files remained.

The [hosted Rust checks](https://github.com/razzeee/gilt/actions/runs/52574326058/job/162674356678)
at `1372317c` included the path checks from `995976c2`. All 81 project tests,
42 navigation tests and 46 navigation tests with editor support passed.
A separate Python test failed on a valid alias. `bc846d69` includes the fix.

At `28bf3ddc`, all 11 focused standalone tests and the smoke check passed.
At `6a199819`, the documented project example exited with status 2 in JSONL
mode and emitted no partial results for the legacy path. After the rename,
verification found the counterexample `x = 1`. The `verify.proof` policy and
historical evidence tests remain in place. Full suite reruns are pending.
