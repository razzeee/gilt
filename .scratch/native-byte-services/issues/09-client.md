# 09: Send PNG images entirely from gilt

**What to build:** Run a native Pixelflut client with a numeric address, PNG path, port, offsets and pass count. The executable needs no Python process.

**Blocked by:** 03: Replay buffers over TCP; 07: Decode PNG images in an external package; 08: Encode Pixelflut commands as a reusable package

**Status:** ready-for-agent

**Requirements:** REQ-client, REQ-evidence

- [ ] Compare exact receiver bytes for one and multiple passes on a single connection. Test a controlled stop for continuous mode and a fresh deadline per pass.
- [ ] Observe a local listener to confirm empty frames, late PNG errors and exhausted storage never connect. Exit with a diagnostic on transport failure.
- [ ] Run with the ordinary buffer implementation. Document installation, sample commands, server alpha requirements and when to use the existing Python client.
