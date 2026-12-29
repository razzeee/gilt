import {spawnSync} from 'node:child_process';
import {readFileSync, unlinkSync, writeFileSync} from 'node:fs';
import {isDeepStrictEqual} from 'node:util';

function model({steps, failures}) {
  const events = [];
  const decisions = [];
  const pending = [];
  const accepted = new Set();
  let active = true;
  let id = 0;
  for (const step of steps) {
    if (step === 'c') {
      decisions.push({accepted: active, publications: []});
      active = false;
    } else if (step === 'r') {
      const task = pending.shift();
      events.push(`received ${task.id}`);
      if (pending.length) {
        const next = pending[0].id;
        events.push(`wake ${next}`, `sent ${next}`, `succeeded ${next}`);
      }
      events.push('number 0', 'byte 0');
      const decision = {accepted: active, publications: []};
      if (active) {
        if (failures.includes(task.source)) active = false;
        else accepted.add(task.source);
        if (accepted.size === 2) {
          decision.publications.push([17, 29]);
          active = false;
        }
      }
      decisions.push(decision);
    } else {
      events.push(`spawn ${id}`, `run ${id}`);
      if (pending.length) events.push(`wait ${id}`);
      else events.push(`sent ${id}`, `succeeded ${id}`);
      pending.push({id, source: step});
      id++;
    }
  }
  events.push('flush 0');
  return {events, decisions};
}

function channel(actions, mode) {
  const sources = [...actions.replaceAll('r', '')];
  const program = actions[1] === 'r' ? './early' : './late';
  const run = spawnSync(program, sources, {
    env: {...process.env, [mode]: 'channel.trace'}, encoding: 'utf8',
  });
  if (run.error) throw run.error;
  return run;
}

function record(actions, limit) {
  const run = channel(actions, 'GILT_TASK_RECORD');
  if (run.status !== 0) throw new Error(run.stderr);
  const events = readFileSync('channel.trace', 'utf8').trimEnd().split('\n');
  unlinkSync('channel.trace');
  const complete = events.pop() === 'complete' && events.length < limit;
  const delivered = run.stdout.trimEnd().split('\n');
  return {events: events.slice(0, limit), complete, delivered};
}

export function replay(create, trace) {
  const {schedule, events, complete, delivered} = trace;
  const actions = schedule.steps.replace('c', '');
  if (!complete || delivered?.length !== 2 || !['12rr', '21rr', '1r2r', '2r1r'].includes(actions) ||
      !['', '1', '2', '12'].includes(schedule.failures) || events.length < model(schedule).events.length) {
    return {status: 'incomplete', reason: 'trace'};
  }
  writeFileSync('channel.trace', `${events.join('\n')}\ncomplete\n`, {flag: 'wx'});
  const run = channel(actions, 'GILT_TASK_REPLAY');
  unlinkSync('channel.trace');
  if (run.status !== 0) return {status: 'diverged', reason: run.stderr};
  return check(create, schedule, trace);
}

function check(create, schedule, recording) {
  const {steps, failures} = schedule;
  const {events, complete} = recording;
  const trace = {schedule, events, complete, delivered: recording.delivered};
  if (!complete) return {status: 'incomplete', reason: 'trace', trace};
  const sources = [...steps.replace(/[cr]/g, '')];
  const delivered = [...recording.delivered];
  const expected = model(schedule);
  if (!isDeepStrictEqual(events, expected.events) || !isDeepStrictEqual(delivered, sources)) {
    return {status: 'counterexample', trace, expected: expected.events, delivered};
  }
  const publications = [];
  const search = create(pair => publications.push([...pair]));
  const ticket = search.start();
  let index = 0;
  for (const [step, action] of [...steps].entries()) {
    if (action !== 'r' && action !== 'c') continue;
    const source = action === 'r' ? delivered.shift() : null;
    const accepted = source === null ? search.cancel(ticket) :
      search.reply(ticket, BigInt(source), failures.includes(source) ? null : source === '1' ? 17 : 29);
    const actual = {accepted, publications: publications.splice(0)};
    const decision = expected.decisions[index++];
    if (!isDeepStrictEqual(actual, decision)) {
      return {status: 'counterexample', trace, step: step + 1, expected: decision, actual};
    }
  }
  return {status: 'matched'};
}

export function explore(create, limits) {
  const checked = [];
  const recordings = new Map();
  const incomplete = reason => ({status: 'incomplete', reason, checked});
  if (limits.queue < 1) return incomplete('queue');
  const queue = [''];
  while (queue.length) {
    const steps = queue.pop();
    const remaining = [...'12c'].filter(action => !steps.includes(action));
    const actions = steps.replace('c', '');
    const sent = actions.replaceAll('r', '').length;
    const received = steps.split('r').length - 1;
    if (received === 2) {
      for (const failures of ['', '1', '2', '12']) {
        if (checked.length >= limits.schedules) return incomplete('schedules');
        if (!recordings.has(actions)) recordings.set(actions, record(actions, limits.trace));
        const schedule = {steps, failures};
        const result = check(create, schedule, recordings.get(actions));
        if (result.status !== 'matched') return {...result, checked};
        checked.push(schedule);
      }
    }
    if (received < sent) remaining.push('r');
    for (const action of remaining) {
      if (steps.length >= limits.steps) return incomplete('steps');
      if (queue.length >= limits.queue) return incomplete('queue');
      queue.push(steps + action);
    }
  }
  return {status: 'complete', checked};
}
