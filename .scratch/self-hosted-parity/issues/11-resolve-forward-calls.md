# 11: Resolve forward calls

**What to build:** Check acyclic forward uses in bodies, contracts and examples.

**Requirements:** REQ-resolution, REQ-order, REQ-lowering

**Blocked by:** 03: Call helpers with several arguments

**Status:** done

- [x] Preserve public order and reject duplicate names, bad calls and unsupported cycles at their uses.
- [x] Move a helper after a caller and its example. Check the original use span on a wrong-arity call.
