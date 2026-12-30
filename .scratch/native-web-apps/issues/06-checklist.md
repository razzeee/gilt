# 06: Complete the release checklist

**What to build:** Run one checklist on both hosts using reusable components, four independent switches, progress and a Publish button.

**Requirements:** REQ-checklist, REQ-components, REQ-access

**Blocked by:** 03: Open the counter on Linux; 04: Open the counter in a browser

**Status:** ready-for-agent

- [ ] Check all sixteen combinations against independent progress counts. Allow publication only with four switches on and clear it on any subsequent change.
- [ ] Use shared rows, columns, styles and spacing. Check accessible switch states and progress with keyboard and pointer on both hosts.
- [ ] Reject duplicate sibling identities before replacing the working view. Require no application-specific host changes.
