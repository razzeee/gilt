# 01: Join a scoped child task

**What to build:** Run a cooperative child with a scalar result. Observe completion exactly once, reject escaping handles and drain the scope on ordinary and early exits.

**Requirements:** REQ-scope, REQ-outcomes, REQ-runtime

**Blocked by:** None (can start immediately)

**Status:** ready-for-agent

- [ ] A cooperative child returns one typed result observed once by join or cleanup on normal and early exits.
- [ ] Reject escaping handles and duplicate joins. Parent storage stays live until all children finish.
