# 27: Emit larger direct images

**What to build:** Execute code beyond two 64 KiB blocks without passing the stream as command arguments.

**Requirements:** REQ-capacity

**Blocked by:** None (can start immediately)

**Status:** done

- [x] Check offset bounds and interrupted writes.
- [x] Cross the image boundary with a reachable final branch and compare its result with an independent oracle.
- [x] Stream or grow the instruction and relocation tables in pure, lower and elf. Diagnose exhaustion before indexing a full table. Run the Rust cache regression with a fresh compiler.
