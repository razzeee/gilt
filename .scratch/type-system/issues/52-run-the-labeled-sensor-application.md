# 52: Run the labeled sensor application

**What to build:** Exercise a shared native and browser policy. Independently detect the wrong length unit and a missing finite guard. Separate policy proof from adapter tests.

**Requirements:** REQ-float-proof, REQ-string-proof, REQ-string-targets, REQ-float-targets

**Blocked by:** 34: Run native floating-point policies; 35: Run browser floating-point policies; 43: Return owned native strings; 44: Exchange labels with JavaScript

**Status:** ready-for-agent

- [ ] Run the same reviewed label and reading policy on native and browser targets using short, overlong, nonfinite and rounding-sensitive inputs.
- [ ] Mutate the length unit and finite guard separately. Both faults fail under fixed expectations. Record proof and adapter execution separately.
