import assert from 'node:assert/strict';
import {createSearch} from './lifecycle.mjs';
import {decodePage} from './app/program.mjs';

const pending = [];
const updates = [];
const request = (query, callbacks) => pending.push({query, ...callbacks});
const publish = state => updates.push(state);
const owner = new AbortController();
const app = createSearch({request, publish, decodePage, signal: owner.signal});
app.start('old');
app.start('new');
assert.deepEqual(pending.map(r => r.query), ['old', 'new']);
assert.equal(updates.at(-1).active, true);
const page = '{"results":[{"title":"東京","id":"18446744073709551615"}]}';
pending[1].success(page);
assert.deepEqual(updates.at(-1), {
  epoch: 2n, active: false, query: 'new', error: null,
  results: [{title: '東京', id: 18446744073709551615n}]
});
pending[0].success('{"results":[]}');
pending[0].failure(Error('late'));
pending[1].success('{"results":[]}');
pending[1].failure(Error('duplicate'));
assert.equal(updates.length, 3);

app.start('invalid');
pending[0].failure(Error('stale while loading'));
assert.equal(updates.length, 4);
const accepted = updates[2].results;
assert.equal(updates.at(-1).results, accepted);
pending[2].success('{"results":[{"title":"broken","id":"01"}]}');
assert.equal(updates.at(-1).active, false);
assert.equal(updates.at(-1).error.path, '$.results[0].id');
assert.equal(updates.at(-1).results, accepted);
pending[2].success(page);
pending[0].success('bad json');
assert.equal(updates.length, 5);

app.start('cancel');
app.cancel();
assert.equal(updates.at(-1).active, false);
assert.equal(updates.at(-1).error, null);
assert.equal(updates.at(-1).results, accepted);
pending[3].failure(Error('cancelled'));
pending[3].success(page);
assert.equal(updates.length, 7);

const mount = () => {
  const owner = new AbortController();
  const app = createSearch({request, publish, decodePage, signal: owner.signal});
  return {app, dispose: () => owner.abort()};
};
const old = mount();
old.app.start('before remount');
old.dispose();
const current = mount();
current.app.start('after remount');
assert.equal(updates.at(-1).epoch, 1n);
pending[4].failure(Error('old mount'));
pending[4].success(page);
old.app.cancel();
old.app.start('disposed');
assert.equal(pending.length, 6);
assert.equal(updates.length, 9);
pending[5].success(page);
assert.equal(updates.length, 10);
assert.equal(updates.at(-1).query, 'after remount');
assert.deepEqual(updates.at(-1).results, accepted);

const last = createSearch({
  request, publish, decodePage, signal: owner.signal, epoch: 18446744073709551614n
});
last.start('last');
assert.throws(() => last.start('overflow'), RangeError);
assert.equal(pending.length, 7);
assert.equal(updates.length, 11);
assert.equal(updates.at(-1).epoch, 18446744073709551615n);
pending.at(-1).failure(Error('offline'));
assert.equal(updates.at(-1).error.message, 'offline');
assert.equal(updates.at(-1).active, false);
assert.throws(() => last.start('still exhausted'), RangeError);
assert.equal(updates.length, 12);

{
  const owner = new AbortController();
  const app = createSearch({
    request, decodePage, signal: owner.signal,
    publish: () => owner.abort()
  });
  app.start('disposed while publishing');
  assert.equal(pending.length, 7);
}

{
  const app = createSearch({
    request, publish, signal: owner.signal,
    decodePage(text) {
      app.start('new during decode');
      return decodePage(text);
    }
  });
  app.start('first');
  pending.at(-1).success(page);
  assert.equal(updates.at(-1).query, 'new during decode');
  assert.equal(updates.at(-1).active, true);
  assert.deepEqual(updates.at(-1).results, []);
}
