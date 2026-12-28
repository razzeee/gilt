# 26: Link a Linux x86-64 object from C

**What to build:** Emit a relocatable ELF object and C header for one scalar function. Link an independent caller and verify symbol visibility, argument widths and return status.

**Blocked by:** 05: Run a direct Linux x86-64 executable

**Status:** done

- [x] An independent C client links the ELF object using the generated header.
- [x] Exported symbols, scalar widths and return status match the documented ABI.
