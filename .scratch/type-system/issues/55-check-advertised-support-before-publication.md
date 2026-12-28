# 55: Check advertised support before publication

**What to build:** Publish a command, dialect, compiler, ABI and target matrix for existing routes. Exercise a rejected mixed build and preserve prior outputs. Require each new route to update this check and report proof, execution, replay and validation separately.

**Requirements:** REQ-capabilities, REQ-extended-scope

**Blocked by:** None (can start immediately)

**Status:** ready-for-agent

- [ ] Match advertised capabilities with public invocations by compiler, dialect, command, target and ABI. Include a negative case per unsupported combination tested.
- [ ] Fail a requested mixed build without changing prior outputs. Report source proof, execution, certificate replay and translation validation independently.
