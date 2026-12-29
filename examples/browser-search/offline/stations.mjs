import {bind, canSearch, count, decodePage, field, render, submitState} from './app/program.mjs';
import {createSearch} from './lifecycle.mjs';

function localSource() {
  const stations = [
    {title: 'Tokyo / 東京', id: '18446744073709551615'},
    {title: 'Kyoto / 京都', id: '2'},
    {title: 'Shin-Osaka / 新大阪', id: '3'}
  ];
  let malformed = true;
  return (query, {success}) => {
    const key = query.toLowerCase();
    const results = stations.filter(row => row.title.toLowerCase().includes(key));
    if (key === 'kyoto' && malformed) {
      malformed = false;
      results[0] = {...results[0], id: '02'};
    }
    setTimeout(() => success(JSON.stringify({results})), 1500);
  };
}

export function mount(root, request = localSource()) {
  const nodes = Object.fromEntries(
    ['query', 'search', 'submit', 'stop', 'retry', 'notice', 'results']
      .map(id => [id, root.getElementById(id)])
  );
  const empty = decodePage('{"results":[]}').results;
  render(nodes, {results: empty, notice: 'Enter a station name.', stop: true, retry: true});
  function input(value) {
    submitState(nodes, {submit: !canSearch(count(value.trim()))});
  }
  input(field(nodes).query);
  let app;
  let lastQuery;
  let canceled = false;
  function publish({active, query, results, error}) {
    lastQuery = query;
    if (active) canceled = false;
    let notice;
    if (active) notice = `Searching for ${query}...`;
    else if (canceled) notice = 'Search canceled.';
    else if (error?.path) notice = `Invalid data at ${error.path}. Retry the search.`;
    else if (error) notice = 'Search failed. Retry the search.';
    else if (!results.length) notice = 'No stations found.';
    else notice = results.length === 1 ? '1 station found.' : `${results.length} stations found.`;
    if (!active && root.activeElement === nodes.stop) nodes.query.focus();
    render(nodes, {
      results: results.length ? results : empty,
      notice, stop: !active, retry: !error && !canceled
    });
  }
  return bind(nodes, {
    query: input,
    search(signal) {
      const query = field(nodes).query.trim();
      if (!canSearch(count(query))) return;
      app ??= createSearch({request, publish, decodePage, signal});
      app.start(query);
    },
    stop() {
      nodes.query.focus();
      canceled = true;
      app.cancel();
    },
    retry() {
      nodes.query.focus();
      field(nodes, {query: lastQuery});
      input(lastQuery);
      app.start(lastQuery);
    }
  });
}
