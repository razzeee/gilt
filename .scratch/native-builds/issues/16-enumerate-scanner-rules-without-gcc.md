# 16: Enumerate scanner rules without GCC

**What to build:** Run the scanner predicates in gilt without compiling generated C. Match all 197,888 independent answers and reject a faulty byte boundary with its input.

**Blocked by:** None (can start immediately)

**Status:** done

- [x] All 197,888 answers match the independent oracle without invoking GCC.
- [x] A boundary mutation fails and reports the triggering input.
