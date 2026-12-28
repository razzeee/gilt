# 41: Validate branches and arithmetic

**What to build:** Check conditional and arithmetic behavior, including traps. For a changed branch or operation, identify the function, source expression and failing input.

**Blocked by:** 07: Check integer arithmetic in direct builds; 08: Run conditional policies; 40: Check final machine code independently

**Status:** done

- [x] The checker agrees with independent expectations for branches, arithmetic and traps.
- [x] A changed branch or operation produces a failing function, expression and input.
