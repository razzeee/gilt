// Integration checks for the compiled policy and real asynchronous adapter.
import assert from 'node:assert/strict';
import {startSearch, cancelSearch, finishSearch} from './policy.mjs';
import {createSearch} from './controller.mjs';
const MAX = (1n << 64n) - 1n;
assert.deepEqual(startSearch({epoch:MAX - 1n,active:false}), {epoch:MAX,active:true,accepted:true});
for (const active of [true,false]) {
  assert.deepEqual(startSearch({epoch:MAX,active}), {epoch:MAX,active,accepted:false});
}
for (const invalid of [1, NaN, Infinity, '1', null, undefined, -1n, MAX + 1n]) {
  assert.throws(() => startSearch({epoch:invalid,active:false}), TypeError);
}
assert.throws(() => startSearch({epoch:0n,active:1}), TypeError);
for (const invalid of [null, undefined, 1, {}, {epoch:0n}]) assert.throws(() => startSearch(invalid), TypeError);
assert.deepEqual(finishSearch({epoch:MAX,active:true}, MAX-1n), {epoch:MAX,active:true,accepted:false});
assert.deepEqual(finishSearch({epoch:MAX,active:true}, MAX), {epoch:MAX,active:false,accepted:true});
const first = startSearch({epoch:0n,active:false});
assert(Object.isFrozen(first));
assert.throws(() => { first.epoch = 4n; }, TypeError);
const done = finishSearch(first,first.epoch);
assert.equal(finishSearch(done,first.epoch).accepted,false);
assert.equal(finishSearch(cancelSearch(first),first.epoch).accepted,false);
let reads = 0;
const captured = startSearch({get epoch() { reads++; return BigInt(reads); }, active:false});
assert.equal(reads,1);
assert.deepEqual(captured,{epoch:2n,active:true,accepted:true});

// Deferred promises let the test select actual completion order without timers.
for (const order of [[0,1,2], [0,2,1], [1,0,2], [1,2,0], [2,0,1], [2,1,0]]) {
  const pending = [];
  const app = createSearch(query => new Promise((resolve, reject) => pending.push({query, resolve, reject})));
  const runs = ['old', 'middle', 'latest'].map(app.start);
  for (const index of order) {
    pending[index].resolve([pending[index].query]);
    await runs[index];
    assert.deepEqual(app.snapshot().results, order.indexOf(2) <= order.indexOf(index) ? ['latest'] : []);
  }
}
{
  const pending = [];
  const app = createSearch(() => new Promise((resolve, reject) => pending.push({resolve, reject})));
  const old = app.start('old');
  app.cancel();
  pending[0].resolve(['cancelled']);
  await old;
  assert.deepEqual(app.snapshot().results, []);
  const stale = app.start('stale');
  app.cancel();
  const latest = app.start('new');
  pending[1].reject(Error('stale failure'));
  await stale;
  assert.equal(app.snapshot().error, '');
  assert.equal(app.snapshot().active, true);
  pending[2].resolve(['new']);
  await latest;
  assert.deepEqual(app.snapshot().results, ['new']);
}
console.log('Passed: full-width ABI, exhaustion, six arrival orders, cancellation and stale errors.');

for (const search of [() => Promise.reject(Error('current failure')), () => Promise.resolve(null)]) {
  const app = createSearch(search);
  await app.start('invalid');
  assert.equal(app.snapshot().active,false);
  assert.notEqual(app.snapshot().error,'');
  assert.deepEqual(app.snapshot().results,[]);
}
console.log('Passed: current errors and invalid payloads consume completion exactly once.');
