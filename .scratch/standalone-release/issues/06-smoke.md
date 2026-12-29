# 06: Start development with the C seed

**What to build:** Make local development setup, build, tests and smoke use the self-hosted compiler. Separate competitor and reference prerequisites. Keep smoke fixtures independent of renamed paths.
**Requirements:** REQ-smoke
**Blocked by:** None
**Status:** done

- [x] Start clean with Rust, Cargo, Blood and installed gilt absent. Run a small reviewed program and check its result and a known counterexample.
- [x] Break the seed and remove a required solver separately. Fail the affected step with its cause. Never count skipped proof as success.

At `dee2f2c4`, default and custom builds passed and preserved the sentinel.
The relocated compiler proved the reviewed program. Its native executable
returned 0 and 255 for those inputs. The faulty body failed at `n=255`.

Seven focused tests passed. The clean smoke fixture excluded Rust, Cargo,
Blood and installed gilt. A broken seed and missing Z3 each produced a
specific failure. The missing solver prevented verification. An independent
smoke run at `46e558c2` passed without Rust or Cargo.
