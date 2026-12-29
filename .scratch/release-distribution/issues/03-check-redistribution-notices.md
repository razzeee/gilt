# 03: Check redistribution notices

**What to build:** Reconcile project grants and notices for shipped code and linked dependencies. Identify external tools separately and require resolution and human review before distribution.

**Requirements:** REQ-licenses

**Blocked by:** 01: Inspect a GNU/Linux release candidate

**Status:** blocked

- [x] Account for project grants, shipped source, linked dependencies and runtime notices separately from external prerequisites.
- [ ] Removing a required notice or leaving a grant unresolved blocks distribution. Record the human review decision.

At `00c98953`, the project adopted GPL-3.0-only for gilt and its embedded
runtime without a runtime exception. Third-party grants remain in force.

At `ae23e8ff`, three local GNU/Linux x86-64 packages had byte-identical
archives and manifests. Offline `--rebuild` from the [source stage](../../../docs/linux-source.md)
with an empty Cargo home reproduced the packaged compiler byte for byte.

| Local artifact | SHA-256 |
| --- | --- |
| Archive | `364e9ea544876c35a3c0a9425dcdc4423205c3548fa1b2fb158a4d29db579630` |
| Manifest | `176a3d5bb3f48ee4ba9af85008e14518b19487fb6c483b3512dbd71c4a06a1aa` |
| `SOURCE.json` | `45b9596f861dc2119f5940cd302feeece18c9ad6c689a35bd6d98c3a3bc83d49` |
| Compiler | `80426a31516a99ada9121b6296dd0d501c0ed4e28212606ce1aabe3aa65229cb` |

The local review obtained the full matching Rust 1.101.0 source and checked
all 51 locked crate archives. ELF inspection matched selected `std`,
`panic_unwind` and `compiler_builtins` functions to installed Rust libraries.
Exact link inputs, build settings, generated sources, grants, notices and
Corresponding Source completeness and delivery remain open.
A trusted human reviewer must resolve these gaps and approve both the exact
archive and manifest SHA-256 digests. No one has authorized distribution.
