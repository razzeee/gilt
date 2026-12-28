# 02: Check arithmetic and guarded branches

**What to build:** Trap on evaluated overflow or division by zero.

**Requirements:** REQ-scalars, REQ-lowering

**Blocked by:** 01: Build a full-width scalar function

**Status:** done

- [x] Skip unselected branches and prove contracts whose mathematical sums exceed u64.
- [x] Run the same zero divisor behind a false guard and a true guard. Only the evaluated division traps.
- [x] Check mathematical preconditions with negative intermediates and values above u64 in direct executables.
