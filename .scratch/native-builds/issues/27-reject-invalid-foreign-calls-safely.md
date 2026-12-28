# 27: Reject invalid foreign calls safely

**What to build:** Return an error for invalid values and failed preconditions. Verify that a subsequent valid call succeeds in the same process.

**Blocked by:** 26: Link a Linux x86-64 object from C

**Status:** done

- [x] An invalid value and a failed precondition each return a defined error.
- [x] A valid call in the same process still returns the expected value.
