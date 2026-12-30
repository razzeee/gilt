# 01: Native library integration for self-hosted gilt

**What to build:** A gilt program calls an external C function to print the version of a prebuilt `wgpu-native` library. The self-hosted compiler builds and links the program without a Rust toolchain.

**Blocked by:** None
**Status:** done
**Requirements:** REQ-native-call, REQ-native-build

- [x] Document how to declare a C function and select a native library. Build the probe with the self-hosted C backend without editing generated C or running a separate linker command.
- [x] Run the probe without a display or GPU. Compare its result with an independent C program calling `wgpuGetVersion` from the same library.
- [x] Verify a Rust-free standalone compiler build and probe build with Cargo and rustc unavailable.
- [x] Check that a missing library or symbol produces an actionable diagnostic and no executable.
- [x] Reject unsupported call signatures and unsupported backends explicitly. Verify that source proofs cannot assume an unchecked external result.

The gilt and C probes both printed `486539521`.
