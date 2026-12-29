# 11: Explain ownership in compiler and editor

**What to build:** Document both compiler subsets and exercise original ranges in diagnostics and editor output. Run the `.gilt` packet example.

**Requirements:** REQ-targets, REQ-diagnostics

**Blocked by:** 09: Reuse packet storage safely

**Status:** done

- [x] Follow the documented packet example with each advertised compiler.
- [x] Compare compiler and editor locations for a conflicting write after multibyte text. Unsupported routes identify the operation.

Both extensions passed before the [source migration](../../standalone-release/spec.md).
