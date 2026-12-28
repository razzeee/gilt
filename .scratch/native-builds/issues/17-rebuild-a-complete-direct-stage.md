# 17: Rebuild a complete direct stage

**What to build:** Build the scanner, rule compiler, table generator, pure compiler and emitter with the direct route. Use the independent rule enumeration to regenerate tables.

**Blocked by:** 06: Reproduce the direct build with the standalone compiler; 15: Compile the bootstrap compiler directly; 16: Enumerate scanner rules without GCC

**Status:** done

- [x] The direct stage builds every required compiler component without external native tools.
- [x] Regenerated scanner tables match the reviewed tables byte for byte.
