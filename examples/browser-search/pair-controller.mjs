import {startSearch, cancelSearch, finishSearch} from './policy.mjs';
import {finishSource} from './pair.mjs';

export function createPairSearch(publish) {
  let state = {epoch: 0n, active: false, first: 0n};
  let pending;

  function start() {
    const next = startSearch(state);
    if (!next.accepted) throw new RangeError('request epochs exhausted');
    state = {...next, first: 0n};
    pending = [];
    return next.epoch;
  }

  function reply(ticket, source, value) {
    const success = value !== null;
    const next = finishSource(state, ticket, source, success);
    if (!next.accepted) return false;
    state = next;
    if (success) pending[Number(source) - 1] = value;
    else pending = [];
    if (next.publish) publish(pending);
    return true;
  }

  function cancel(ticket) {
    if (!finishSearch(state, ticket).accepted) return false;
    state = {...state, ...cancelSearch(state)};
    pending = [];
    return true;
  }

  return {start, reply, cancel};
}
