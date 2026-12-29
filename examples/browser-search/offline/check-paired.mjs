import assert from 'node:assert/strict';
import {pathToFileURL} from 'node:url';
import {resolve} from 'node:path';

const {paired} = await import(pathToFileURL(resolve(process.argv[2], 'stations.mjs')));
const calls = [];
const source = (query, callbacks) => calls.push({query, ...callbacks});
const request = paired([source, source]);
const errors = [];
const publications = [];
function submit(query) {
  const controller = new AbortController();
  request(query, {
    signal: controller.signal,
    success: text => publications.push(JSON.parse(text).results.map(row => row.title)),
    failure: error => errors.push(error.message)
  });
  return controller;
}
function reply(query, ...pages) {
  const group = calls.filter(call => call.query === query);
  assert.equal(group.length, 2);
  pages.forEach((titles, index) => group[index].success(JSON.stringify({
    results: titles.map((title, i) => ({title, id: String(i + 1)}))
  })));
}
async function until(done) {
  for (let i = 0; i < 100 && !done(); i++) await new Promise(resolve => setTimeout(resolve, 2));
  assert.ok(done());
}

submit('fits');
reply('fits', ['A', 'B'], ['C']);
await until(() => publications.length === 1);
submit('over');
reply('over', ['A', 'B'], ['C', 'D']);
await until(() => errors.length === 1);
assert.deepEqual(publications, [['A', 'B', 'C']]);
for (let i = 0; i < 12; i++) submit(`held${i}`).abort();
const held = calls.filter(call => call.query.startsWith('held'));
assert.equal(held.length, 6);
assert.ok(held.every(call => call.signal.aborted));
held[0].failure(Error('ack'));
held[0].failure(Error('duplicate'));
submit('still full');
assert.equal(calls.length, 10);
for (const call of held.slice(1)) call.success('late');
submit('released');
reply('released', ['D'], ['E']);
await until(() => publications.length === 2);
assert.deepEqual(publications, [['A', 'B', 'C'], ['D', 'E']]);
