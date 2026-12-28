# 08: Verify one unsaved revision

**What to build:** Run an explicit bounded proof while navigation stays responsive.

**Requirements:** REQ-proof, REQ-freshness

**Blocked by:** None (can start immediately)

**Status:** done

- [x] Show scope and status, discard late answers and stop children on shutdown.
- [x] Delay a proof across an edit. Navigation must still respond and the obsolete result must never appear.

**Checks:** All 11 focused tests passed on `9d3b1ae` with the editor feature and ignored tests enabled. Navigation answered while the solver was delayed. Editing the document cancelled the obsolete request, and the solver exited on edit, explicit cancellation and shutdown. The tests also covered document scope, proof status, stale versions and recovery. `cargo fmt --check` and `git diff --check` passed. The implementer reported that Clippy and smoke passed.
