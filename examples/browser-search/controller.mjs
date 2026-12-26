// Ordinary JavaScript adapter: this ordering and ownership are tested, not proved.
import {startSearch, cancelSearch, finishSearch} from './policy.mjs';

export function createSearch(search, changed = () => {}) {
  let state = Object.freeze({epoch: 0n, active: false});
  let query = '';
  let results = [];
  let error = '';
  const events = [];
  const snapshot = () => ({epoch: state.epoch, active: state.active, query, results: [...results], error, events: [...events]});
  function notify(message) {
    events.unshift(message);
    events.splice(20);
    changed(snapshot());
  }
  async function start(text) {
    // Fail closed at u64 exhaustion: never wrap and reuse a request ticket.
    const next = startSearch(state);
    if (!next.accepted) throw new RangeError('request epochs exhausted');
    state = next;
    const ticket = state.epoch;
    query = text;
    results = [];
    error = '';
    notify(`Started “${text}” · ticket ${ticket}`);
    try {
      const found = await search(text);
      // Materialize payload before consuming the completion. If iteration throws
      // or re-enters the adapter, the next transition sees the current state.
      const copied = [...found];
      // No await between policy decision and synchronous state publication.
      const completion = finishSearch(state, ticket);
      state = completion;
      if (!completion.accepted) {
        notify(`Ignored stale response · ticket ${ticket}`);
        return;
      }
      results = copied;
      notify(`Published · ticket ${ticket}`);
    } catch (failure) {
      const completion = finishSearch(state, ticket);
      state = completion;
      if (!completion.accepted) {
        notify(`Ignored stale failure · ticket ${ticket}`);
        return;
      }
      error = String(failure);
      notify(`Failed · ticket ${ticket}`);
    }
  }
  function cancel() {
    state = cancelSearch(state);
    notify(`Cancelled · ticket ${state.epoch}`);
  }
  return {start, cancel, snapshot};
}
