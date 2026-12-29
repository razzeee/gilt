# 13: Package the C-built command

**What to build:** Assemble a private GNU/Linux x86-64 trial archive with public command `gilt`, supporting files, examples and a manifest of inputs, runtime requirements and per-file types, modes, sizes and digests.
**Requirements:** REQ-package, REQ-guidance, REQ-version
**Blocked by:** 02: Rename bootstrap inputs; 10: Bundle standalone guidance
**Status:** done

- [x] Verify the executable against an independent C build. Relocate and run it without checkout or Rust. Check metadata against the actual executable and inventory.
- [x] Reject public `stage/gilt`, hidden reference binaries, undeclared files and host paths. Put a failing reference command on PATH and confirm no request invokes it.

At `2f890a45`, `scripts/package_trial.py write` and `check` built the
private GNU/Linux x86-64 trial without Rust on `PATH`. Both runs passed
16 solver checks. The independent build matched all 62 entries and the
manifest. The archive SHA-256 was
`35f3e1ee82a55a7b2520e78434ad9f55bf369ec52bc7149a26d458d907e4d4ab`.
A separate GCC build of the launcher matched `gilt` byte for byte.
The installed executables require `libc.so.6` and glibc 2.38 on this build.

After relocation, version, help, skills, samples, the edition 1 type
check and an unsupported request ran with only a failing `gilt` on
`PATH`. None called it. The tests rejected `stage/gilt`, a hidden
reference entry, an extra file, a changed launcher, a build path and
changes to runtime, capabilities, entries, version and revision.

The Python suite at `15235acd` ran 627 tests with 106 skips and no
failures. After merging the CI changes, 30 package and capability tests
passed without Rust. The reference manifest test needed Cargo. All 16
manifest, workflow and policy tests passed with Cargo available.
This local check does not qualify another host or authorize distribution.
