# 06: Reproduce the direct build with the standalone compiler

**What to build:** Feed the same typed operations to the emitter from a rebuilt standalone stage. Run the full byte domain with Rust, Cargo, Python and native build tools absent.

**Blocked by:** 05: Run a direct Linux x86-64 executable

**Status:** done

- [x] A rebuilt standalone stage produces the executable with Rust, Cargo, Python and external native build tools unavailable.
- [x] All 256 outputs match independent expectations.
