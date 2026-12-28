# 03: Navigate runtime scopes

**What to build:** Follow locals, arrays, loops, owners and borrowed slices.

**Requirements:** REQ-runtime

**Blocked by:** 01: Navigate recovered source precisely

**Status:** done

- [x] Show the supported dialect without implying proof.
- [x] Shadow a binding in a nested loop and confirm navigation returns to the outer declaration after the block.

**Checks:** The merged tree at `c3a95b7` passed seven navigation tests with default features and nine with `editor`. All four editor verification tests passed in both runs, including the Z3 test. Runtime tests cover nested loop shadowing, invariant indices, arrays, owners and scoped borrows. Hover identifies the runtime dialect and says no proof ran. Formatting, the staged diff check and all three smoke rounds passed.
