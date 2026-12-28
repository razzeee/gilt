# 09: Invalidate project proof results

**What to build:** Track dependencies, configuration and trusted inputs.

**Requirements:** REQ-freshness, REQ-proof

**Blocked by:** 08: Verify one unsaved revision

**Status:** done

- [x] Cancel obsolete jobs and clear diagnostics after changes or closure.
- [x] Replace a trusted input while a proof runs and check that closing the workspace stops all remaining solver children.
- [x] Extend ticket 10's document replay to project proofs. Use the same project, proof mode and trusted baseline in the CLI command. Withhold the command and identify differences if any saved input differs from the verified snapshot.

**Checks:** All 10 editor verification tests passed on `3a87da8` with ignored tests enabled. Inline replay proved the original caller. Modular replay reported `contract-insufficient`. Both rejected the changed contract. Replacing each trusted input or removing the workspace stopped the solver. The implementer reported that the regression failed before the fix and passed afterward, along with the full suite with LLVM on PATH, 12 CLI checks, formatting, Clippy and smoke.
