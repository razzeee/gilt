# 21: Bound and recover the native cache

**What to build:** Vary compiler, ABI and options, interrupt a write and damage an entry. Rebuild safely, respect a disk limit and report retained bytes.

**Blocked by:** 19: Reuse unchanged native functions

**Status:** done

- [x] Changed ABI, compiler or options cannot reuse incompatible entries.
- [x] Interrupted and corrupt entries recover safely and reported retained bytes stay within the configured limit.
