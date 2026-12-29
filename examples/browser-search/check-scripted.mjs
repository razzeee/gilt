import assert from 'node:assert/strict';
import {spawnSync} from 'node:child_process';
import {createPairSearch} from './pair-controller.mjs';

function run(order, left, right, current = 1) {
  const result = spawnSync(process.argv[2], [order, left, right, current, 7, 3], {encoding: 'utf8'});
  assert.ifError(result.error);
  return result;
}

for (const order of ['forward', 'reverse']) {
  const publications = [];
  const search = createPairSearch(pair => publications.push(pair));
  const old = search.start();
  const ticket = search.start();
  const result = run(order, 17, 29);
  assert.equal(result.status, 0, result.stderr);
  const arrivals = order === 'forward' ? '1\n17\n2\n29\n' : '2\n29\n1\n17\n';
  assert.equal(result.stdout, arrivals + '1\n17\n29\n');
  const stale = run(order, 17, 29, 2);
  assert.equal(stale.status, 0, stale.stderr);
  assert.equal(stale.stdout, arrivals + '0\n7\n3\n');
  const [first, firstValue, second, secondValue] = result.stdout.trim().split('\n').map(BigInt);
  assert.equal(search.reply(ticket, first, firstValue), true);
  assert.equal(search.cancel(old), false);
  assert.equal(search.reply(ticket, first, 99n), false);
  assert.equal(search.reply(old, second, 99n), false);
  assert.deepEqual(publications, []);
  assert.equal(search.reply(ticket, second, secondValue), true);
  assert.equal(search.reply(ticket, first, 99n), false);
  assert.deepEqual(publications, [[17n, 29n]]);

  const current = search.start();
  const cancelled = run('cancel', 41, 52);
  assert.equal(cancelled.status, 2);
  assert.equal(cancelled.stderr, 'gilt: task cancelled\ntask 0: succeeded\ntask 1: cancelled\n');
  assert.equal(cancelled.stdout, '1\n41\n');
  assert.equal(search.reply(current, ...cancelled.stdout.trim().split('\n').map(BigInt)), true);
  assert.equal(search.cancel(current), true);
  assert.equal(search.cancel(current), false);
  assert.equal(search.reply(current, 2n, 52n), false);
  assert.equal(search.reply(current, 1n, null), false);
  assert.deepEqual(publications, [[17n, 29n]]);

  const request = search.start();
  const failed = run(order, 41, 0);
  assert.equal(failed.status, 2);
  const left = order === 'forward' ? 'succeeded' : 'cancelled';
  assert.equal(failed.stderr, `gilt: assertion failed: assert(x)\ntask 0: ${left}\ntask 1: failed\n`);
  assert.equal(failed.stdout, order === 'forward' ? '1\n41\n' : '');
  if (failed.stdout) {
    assert.equal(search.reply(request, ...failed.stdout.trim().split('\n').map(BigInt)), true);
  }
  assert.equal(search.reply(request, 2n, null), true);
  assert.equal(search.reply(request, 2n, 52n), false);
  assert.equal(search.reply(request, 1n, 41n), false);
  assert.equal(search.reply(request, 2n, null), false);
  assert.deepEqual(publications, [[17n, 29n]]);
}
