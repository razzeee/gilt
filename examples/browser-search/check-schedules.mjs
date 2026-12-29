import assert from 'node:assert/strict';
import {readFileSync, writeFileSync} from 'node:fs';
import {createPairSearch} from './pair-controller.mjs';
import {explore, replay} from './schedules.mjs';

const limits = {queue: 16, steps: 5, schedules: 96, trace: 32};
const result = explore(createPairSearch, limits);
assert.equal(result.status, 'complete', JSON.stringify(result));
const expected = new Set();
for (const order of ['12rr', '21rr', '1r2r', '2r1r']) {
  for (const failures of ['', '1', '2', '12']) {
    expected.add(`${order}:${failures}`);
    for (let i = 0; i <= order.length; i++) {
      expected.add(`${order.slice(0, i)}c${order.slice(i)}:${failures}`);
    }
  }
}
assert.equal(result.checked.length, 96);
assert.deepEqual(result.outcomes.get('12crr:'), ['cancelled 0', 'cancelled 1', 'succeeded 2', 'cancelled 3']);
assert.deepEqual(result.outcomes.get('12rr:1'), ['failed 0', 'cancelled 1', 'succeeded 2', 'cancelled 3']);
assert.deepEqual(result.outcomes.get('21rr:1'), ['succeeded 0', 'failed 1', 'succeeded 2', 'succeeded 3']);
assert.deepEqual(new Set(result.checked.map(({steps, failures}) => `${steps}:${failures}`)), expected);
for (const [reason, value] of Object.entries({queue: 2, steps: 4, schedules: 95, trace: 16})) {
  const partial = explore(createPairSearch, {...limits, [reason]: value});
  assert.equal(partial.status, 'incomplete');
  assert.equal(partial.reason, reason);
  assert.ok(partial.checked.length < 96);
  if (reason === 'schedules') assert.deepEqual(partial.checked, result.checked.slice(0, 95));
  if (reason === 'trace') {
    assert.equal(partial.trace.events.length, 16);
    assert.equal(replay(createPairSearch, partial.trace).status, 'incomplete');
  }
}

const controller = readFileSync('pair-controller.mjs', 'utf8');
writeFileSync('faulty.mjs', controller.replace('if (next.publish)', 'if (success)'));
const faulty = await import('./faulty.mjs');
const failure = explore(faulty.createPairSearch, limits);
assert.equal(failure.status, 'counterexample');
assert.equal(failure.step, failure.trace.schedule.steps.indexOf('r') + 1);
assert.deepEqual(failure.expected.publications, []);
assert.equal(failure.actual.publications.length, 1);
const trace = JSON.parse(JSON.stringify(failure.trace));
const repeated = replay(faulty.createPairSearch, trace);
assert.equal(repeated.status, 'counterexample');
assert.equal(repeated.step, failure.step);
assert.deepEqual(repeated.actual, failure.actual);
assert.equal(replay(createPairSearch, trace).status, 'matched');
assert.equal(replay(createPairSearch, {...trace, events: trace.events.slice(0, -1)}).status, 'incomplete');
trace.events[1] = 'spawn 0';
const changed = replay(createPairSearch, trace);
assert.equal(changed.status, 'diverged');
assert.match(changed.reason, /event 2: expected spawn 0, got spawn 1/);
