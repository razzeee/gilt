# 27: Run signed adjustments after installation

**What to build:** Build the signed example and check the remaining widths, conversions and arithmetic boundaries. Compare installed proof failures with production results.

**Requirements:** REQ-standalone, REQ-signed

**Blocked by:** 14: Convert across integer signs and widths; 26: Run the packet policy after installation

**Status:** done

- [x] Run signed adjustments, width conversions and both endpoint operations on the installed stage.
- [x] A faulty adjustment yields a replayable witness on each compiler. Compare classifications and original spans without requiring identical solver choices.
