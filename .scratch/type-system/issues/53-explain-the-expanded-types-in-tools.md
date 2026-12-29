# 53: Explain the expanded types in tools

**What to build:** Check hover, formatting, highlighting and original error ranges for integer, float and string cases. Publish the packet and temperature examples in guides and bundled help.

**Requirements:** REQ-tools, REQ-format, REQ-diagnostics

**Blocked by:** 02: Explain aliases in the editor; 14: Convert across integer signs and widths; 31: Execute double-precision measurements; 41: Join and slice labels

**Status:** done

- [x] Check hover, formatting twice, diagnostic spans and highlighting for new types and same-spelling identifiers.
- [x] Run the documented packet and temperature examples. Check that the reference, user guides and bundled guidance agree on supported operations.

The original check covered both extensions. Use `.gilt` for all examples after migration.
