import assert from 'node:assert/strict';
import {startSearch, cancelSearch, finishSearch} from './policy.mjs';
import {finishSource} from './pair.mjs';

const max = (1n << 64n) - 1n;
const initial = {epoch: max - 2n, active: false};
const old = startSearch(initial);
const group = {...startSearch(old), first: 0n};
assert.equal(group.epoch, max);
assert.equal(startSearch(group).accepted, false);

for (const source of [1n, 2n]) {
  const other = 3n - source;
  const first = finishSource(group, max, source, true);
  assert.deepEqual(first, {epoch: max, active: true, first: source, accepted: true, publish: false});
  const ignored = {...first, accepted: false};
  for (const success of [true, false]) {
    assert.deepEqual(finishSource(first, max, source, success), ignored);
    assert.deepEqual(finishSource(first, old.epoch, other, success), ignored);
    assert.deepEqual(finishSource(first, max, 3n, success), ignored);
  }
  const cancelled = {...first, ...cancelSearch(first)};
  const failed = finishSource(first, max, other, false);
  assert.deepEqual(failed, {...first, active: false});
  const done = finishSource(first, max, other, true);
  assert.deepEqual(done, {...finishSearch(first, max), first: source, publish: true});
  for (const closed of [cancelled, failed, done]) {
    assert.deepEqual(finishSource(closed, max, other, true), {...ignored, active: false});
  }
  assert.throws(() => finishSource(first, max + 1n, other, true), TypeError);
}
