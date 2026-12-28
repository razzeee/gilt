# 10: Rehearse a stale-result repair

**What to build:** Score known callback fixes and hidden ordering failures offline.

**Requirements:** REQ-maintenance

**Blocked by:** None (can start immediately)

**Status:** ready-for-agent

- [ ] Preserve historical study protocols and keep new trials disabled.
- [ ] Deliver an older completion after a new success. A partial fix that passes ordinary ordering must fail the hidden case.
