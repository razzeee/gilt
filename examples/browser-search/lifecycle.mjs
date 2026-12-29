import {startSearch, cancelSearch, finishSearch} from './policy.mjs';

export function createSearch({request, publish, decodePage, signal, epoch = 0n}) {
  let state = Object.freeze({
    epoch, active: false, query: '', results: Object.freeze([]), error: null
  });
  let pending;
  signal.addEventListener('abort', () => pending?.abort(), {once: true});

  function update({epoch, active}, changes) {
    const snapshot = Object.freeze({...state, epoch, active, ...changes});
    state = snapshot;
    publish(snapshot);
    return snapshot;
  }

  function start(query) {
    if (signal.aborted) return;
    const next = startSearch(state);
    if (!next.accepted) throw new RangeError('request epochs exhausted');
    const ticket = next.epoch;
    const previous = pending;
    pending = undefined;
    const issued = update(next, {query, error: null});
    previous?.abort();
    if (signal.aborted || state !== issued) return;
    pending = new AbortController();

    function finish(changes) {
      if (signal.aborted) return;
      const decision = finishSearch(state, ticket);
      if (decision.accepted) {
        pending = undefined;
        update(decision, changes);
      }
    }

    function success(text) {
      if (signal.aborted || state !== issued) return;
      let results;
      try {
        results = decodePage(text).results;
      } catch (error) {
        return finish({error});
      }
      finish({results});
    }

    request(query, {success, failure: error => finish({error}), signal: pending.signal});
  }

  function cancel() {
    if (signal.aborted || !state.active) return;
    const current = pending;
    pending = undefined;
    update(cancelSearch(state), {});
    current?.abort();
  }

  return {start, cancel};
}
