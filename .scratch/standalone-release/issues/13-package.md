# 13: Package the C-built command

**What to build:** Assemble a private GNU/Linux x86-64 trial archive with public command `gilt`, supporting files, examples and a manifest of inputs, runtime requirements and per-file types, modes, sizes and digests.
**Requirements:** REQ-package, REQ-guidance, REQ-version
**Blocked by:** 02: Rename bootstrap inputs; 10: Bundle standalone guidance
**Status:** ready-for-agent

- [ ] Verify the executable against an independent C build. Relocate and run it without checkout or Rust. Check metadata against the actual executable and inventory.
- [ ] Reject public `stage/gilt`, hidden reference binaries, undeclared files and host paths. Put a failing reference command on PATH and confirm no request invokes it.
