# 02: Rename bootstrap inputs

**What to build:** Migrate bootstrap sources and their consumers, including generators, seed input lists and package inventories.
**Requirements:** REQ-paths
**Blocked by:** None
**Status:** done

- [x] Match every original input digest and scanner rule. Check both rebuild routes and unpacked inventories for stale paths.
- [x] Remove a renamed input and require a named failure even with the legacy copy present. Preserve reviewed scanner expectations.

At `6b692148`, both scanner inputs kept their hashes. The C seed scanner
check and both rebuild routes passed with the original scanner expectations.
With only `lexer.proof` present, the rebuild reported the missing `lexer.gilt`.

In the unpacked source tree at `96b1a41c`, all 171 compiler inputs matched
the checkout. The package recipe and Linux manifest listed the same 39
bootstrap files. Neither inventory contained a `.proof` input.
