# 21: Check the JavaScript transfer

**What to build:** Run the transfer policy through a JavaScript host and check its public result against independent expectations.

**Requirements:** REQ-portability, REQ-executable

**Blocked by:** 13: Report what a build checked; 17: Prove transfer outcomes

**External blocker:** data-types-collections 09: Exchange nested values on the web (resolved in 1531fd3)

**Status:** ready-for-agent

- [ ] Exercise both compilers where supported. Check ordinary, rejected and full-width cases including values above the safe JavaScript integer range. Preserve existing browser record behavior.
- [ ] Catch a rounded balance or incorrect acceptance field. Identify the module and export, report unsupported combinations and state the limits of these examples.
