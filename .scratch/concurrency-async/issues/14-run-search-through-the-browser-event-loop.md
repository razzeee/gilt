# 14: Run search through the browser event loop

**What to build:** Yield between batches, dispose listeners on unmount and invalidate old groups across remount. Test callbacks that arrive after an abort request.

**Requirements:** REQ-browser, REQ-cancel

**Blocked by:** 11: Join two scripted search sources

**External blockers:** browser-applications 09: Reject stale request completions

**Triage:** ready-for-agent

Set the status to `ready-for-agent` once all external blockers are done. The tracker checks local blockers separately.

**Status:** ready-for-agent

- [ ] Run both completion orders in a real browser while input and cancel remain responsive. Check listener disposal and bounded work per turn.
- [ ] Deliver callbacks after abort and after remount. No old group may publish or trigger duplicate requests.
