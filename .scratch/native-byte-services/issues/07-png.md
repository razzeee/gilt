# 07: Decode PNG images in an external package

**What to build:** A gilt consumer imports a libpng package, reads dimensions and emits blocks of straight RGBA8 pixels in row order.

**Blocked by:** 06: Call a native library from a package

**Status:** done

**Requirements:** REQ-png, REQ-native, REQ-life

- [x] Compare hand-specified bytes for noninterlaced grayscale, palette transparency, RGB and RGBA images up to eight bits per sample. Preserve sample values without gamma conversion.
- [x] Bound encoded bytes, dimensions, decoded size and allocations before expansion. Distinguish oversized, malformed and unsupported input, including interlaced and 16-bit images.
- [x] Check finalization for bad checksums, truncation and missing end markers. Release resources after every failure. Confirm unrelated programs build without libpng.
