# 08: Encode Pixelflut commands as a reusable package

**What to build:** A gilt consumer passes raw RGBA blocks and offsets to a standalone protocol package and reads the sealed commands without a decoder or network connection.

**Blocked by:** 02: Build reusable byte buffers; 05: Consume a local gilt package

**Status:** ready-for-agent

**Requirements:** REQ-protocol, REQ-store, REQ-package

- [ ] Check independent command strings for alpha 0, 1, 254 and 255. Skip invisible pixels, emit RGB for opaque pixels and preserve partial alpha as RGBA.
- [ ] Exercise row and block boundaries, decimal transitions, nonzero offsets and fully transparent frames.
- [ ] Reject invalid dimensions, coordinate overflow, missing or surplus pixels and exhausted capacity without exposing a partial sealed frame.
