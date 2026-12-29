# 09: Check every finite input

**What to build:** Let a file check find errors outside the named examples.

**Requirements:** REQ-domain

**Blocked by:** 05: Run samples from gilt

**Status:** done

- [x] Compare all values of small finite domains with independent expected results, including signed or unsigned boundaries supported by production and arithmetic errors.
- [x] Detect a boundary fault missed by named examples, report the input and pass the repair under the original contract.
- [x] Reject unsupported domains explicitly and distinguish incomplete checks from exhaustive success.
