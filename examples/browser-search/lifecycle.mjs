import {startSearch, cancelSearch, finishSearch} from './policy.mjs';

export function createSearch({request, publish, decodePage, signal, epoch = 0n}) {
  let state = Object.freeze({
    epoch, active: false, query: '', results: Object.freeze([]), error: null
  });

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
    const issued = update(next, {query, error: null});
    if (signal.aborted || state !== issued) return;

    function finish(changes) {
      if (signal.aborted) return;
      const decision = finishSearch(state, ticket);
      if (decision.accepted) update(decision, changes);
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

    request(query, {success, failure: error => finish({error})});
  }

  function cancel() {
    if (!signal.aborted && state.active) update(cancelSearch(state), {});
  }

  return {start, cancel};
}
