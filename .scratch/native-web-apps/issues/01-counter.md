# 01: Run a typed counter

**What to build:** Let an author run a counter from a single application entry with the self-hosted compiler and replay button presses through the public runner.

**Requirements:** REQ-project, REQ-state

**Blocked by:** None

**Status:** ready-for-agent

- [ ] Start at zero and observe one and two after two activations. Use typed messages, a pure update and a pure view without handwritten host code.
- [ ] Replay an immediately completed effect. Observe the initiating state and view before the completion takes effect.
- [ ] Reject a mismatched handler or property at the offending expression. Keep ordinary programs working without an application entry.
