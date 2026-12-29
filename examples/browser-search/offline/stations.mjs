import {bind, canSearch, count, decodePage, field, initial, render, submitState} from './app/program.mjs';
import {createSearch} from './lifecycle.mjs';
import {createPairSearch} from './pair-controller.mjs';

const outstanding = new Set();
const maxOutstanding = 6;
const maxResults = 3;

export function paired(sources) {
  if (sources.length !== 2) throw new RangeError('expected two station sources');
  const requests = [sources[0], sources[1]];
  let deliver;
  const pair = createPairSearch(pages => {
    const results = pages.flat().map(({title, id}) => ({title, id: String(id)}));
    deliver(JSON.stringify({results}));
  });
  return (query, {success, failure, signal}) => {
    if (outstanding.size + requests.length > maxOutstanding) {
      failure(new RangeError('Too many outstanding station requests'));
      return;
    }
    const ticket = pair.start();
    deliver = success;
    const queue = [];
    const children = requests.map(() => new AbortController());
    const pending = new Set(children);
    for (const child of children) outstanding.add(child);
    let rows = 0;
    let timer;
    function stop() {
      pair.cancel(ticket);
      clearTimeout(timer);
      queue.length = 0;
      for (const child of pending) child.abort();
    }
    signal.addEventListener('abort', stop, {once: true});
    function processNext() {
      const {source, text, error} = queue.shift();
      let results;
      try {
        if (error) throw error;
        results = decodePage(text).results;
        rows += results.length;
        if (rows > maxResults) throw new RangeError('Too many stations in the combined result');
      } catch (reason) {
        if (pair.reply(ticket, source, null)) {
          stop();
          failure(reason);
        }
        return;
      }
      pair.reply(ticket, source, results);
      if (queue.length) timer = setTimeout(processNext, 1);
    }
    requests.forEach((request, index) => {
      const child = children[index];
      function enqueue(reply) {
        if (!pending.delete(child)) return;
        outstanding.delete(child);
        if (signal.aborted || child.signal.aborted) return;
        queue.push({source: BigInt(index + 1), ...reply});
        if (queue.length === 1) timer = setTimeout(processNext, 1);
      }
      if (signal.aborted) return enqueue({error: signal.reason});
      try {
        request(query, {
          signal: child.signal, success: text => enqueue({text}), failure: error => enqueue({error})
        });
      } catch (error) {
        enqueue({error});
      }
    });
  };
}

function localSource(stations) {
  let malformed = true;
  return (query, {success, failure, signal}) => {
    const key = query.toLowerCase();
    const results = stations.filter(row => row.title.toLowerCase().includes(key));
    if (key === 'kyoto' && results.length && malformed) {
      malformed = false;
      results[0] = {...results[0], id: '02'};
    }
    const timer = setTimeout(() => success(JSON.stringify({results})), 1500);
    signal.addEventListener('abort', () => {
      clearTimeout(timer);
      failure(signal.reason);
    }, {once: true});
  };
}

export function mount(root, request = [
  localSource([{title: 'Tokyo / 東京', id: '18446744073709551615'}]),
  localSource([{title: 'Kyoto / 京都', id: '2'}, {title: 'Shin-Osaka / 新大阪', id: '3'}])
]) {
  if (Array.isArray(request)) request = paired(request);
  const nodes = Object.fromEntries(
    ['query', 'search', 'submit', 'stop', 'retry', 'notice', 'results']
      .map(id => [id, root.getElementById(id)])
  );
  const empty = decodePage('{"results":[]}').results;
  function disabled(value) {
    return !canSearch(count(value.trim()));
  }
  let app;
  let canceled = false;
  let latest;
  function publish(snapshot, signal) {
    latest = snapshot;
    const {active, query, results, error} = snapshot;
    if (active) canceled = false;
    let notice;
    if (active) notice = `Searching for ${query}...`;
    else if (canceled) notice = 'Search canceled.';
    else if (error?.path) notice = `Invalid data at ${error.path}. Retry the search.`;
    else if (error) notice = 'Search failed. Retry the search.';
    else if (!results.length) notice = 'No stations found.';
    else notice = results.length === 1 ? '1 station found.' : `${results.length} stations found.`;
    if (!active && root.activeElement === nodes.stop) nodes.query.focus();
    if (signal.aborted || latest !== snapshot) return;
    render(nodes, {
      results: results.length ? results : empty,
      notice, stop: !active, retry: !error && !canceled
    });
  }
  return bind.withView(nodes, {
    query(value) {
      submitState(nodes, {submit: disabled(value)});
    },
    search(signal) {
      const query = field(nodes).query.trim();
      if (!canSearch(count(query))) return;
      app ??= createSearch({request, publish: state => publish(state, signal), decodePage, signal});
      app.start(query);
    },
    stop() {
      if (!latest?.active) return;
      canceled = true;
      app.cancel();
    },
    retry(signal) {
      if (!latest?.error && !canceled) return;
      const {query} = latest;
      field(nodes, {query});
      submitState(nodes, {submit: disabled(query)});
      app.start(query);
      if (!signal.aborted) nodes.query.focus();
    }
  }, initial, {
    submit: disabled(field(nodes).query), results: empty,
    notice: 'Enter a station name.', stop: true, retry: true
  });
}
