# 05: Run a direct Linux x86-64 executable

**What to build:** Use a gilt-written emitter to run a verified byte identity function through the existing native input protocol without an external compiler, assembler or linker.

**Blocked by:** 01: Preserve scalar semantics through typed IR; 02: Select a target and output kind

**Status:** done

- [x] The Linux loader runs the ELF executable without an external compiler, assembler or linker at build time.
- [x] All byte values round-trip and out-of-range input fails.
