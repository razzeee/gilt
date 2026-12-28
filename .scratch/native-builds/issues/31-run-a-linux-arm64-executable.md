# 31: Run a Linux ARM64 executable

**What to build:** Generate and run a direct scalar ELF executable on ARM64. Record whether execution used native hardware or emulation.

**Blocked by:** 01: Preserve scalar semantics through typed IR; 02: Select a target and output kind

**Status:** done

- [x] An ARM64 Linux runner executes the scalar ELF binary and returns the expected values.
- [x] Evidence identifies native or emulated execution separately from compilation.

At `af6c7b7`, `readelf` confirmed AArch64 ELF binaries without an interpreter.
The build recorded `execution: not-run`. On Linux x86-64, `qemu-aarch64-static`
emulated both binaries. Each matched its oracle for all 256 byte inputs and
rejected six malformed requests with exit status 4. The SHA-256 digests were
`411c618fafd056920966120e085547281564d1e370e9ef313ec1bb9fbbcf6129` and
`c16c32206f195ec4594d41e9ab9a9ebe39ac739727243c924360765942611569`.
