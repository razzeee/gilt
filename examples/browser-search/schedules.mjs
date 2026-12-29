import {spawnSync} from 'node:child_process';
import {mkdtempSync, readFileSync, rmSync, writeFileSync} from 'node:fs';
import {isDeepStrictEqual} from 'node:util';

function model({steps, failures}) {
  const events = ['spawn 0', 'spawn 1'];
  const delivered = [];
  let failed = false;
  const decisions = [];
  const pending = [];
  const accepted = new Set();
  let active = true;
  let id = 0;
  for (const step of steps) {
    if (step === 'c') {
      if (active) {
        for (let i = delivered.length; i < 2; i++) events.push(`cancelled ${i}`);
        if (pending.length === 2) events.push('cancelled 3');
      }
      decisions.push({accepted: active, publications: []});
      active = false;
    } else if (step === 'r') {
      const task = pending.shift();
      const decision = {accepted: active, publications: []};
      if (active) {
        const child = delivered.length;
        events.push(`run ${child}`);
        if (failures.includes(task.source)) {
          events.push(`failed ${child}`);
          if (!child) events.push('cancelled 1');
          if (pending.length) events.push('cancelled 3');
          events.push('failure assertion failed');
          active = false;
          failed = true;
        } else {
          events.push(`succeeded ${child}`, `received ${task.id}`);
          if (pending.length) events.push('wake 3', 'sent 3', 'succeeded 3');
          events.push('number 0', 'byte 0');
          delivered.push(task.source);
          accepted.add(task.source);
        }
        if (accepted.size === 2) {
          decision.publications.push([17, 29]);
          active = false;
        }
      }
      decisions.push(decision);
    } else {
      const sender = id++ + 2;
      if (active) {
        events.push(`spawn ${sender}`, `run ${sender}`);
        if (pending.length) events.push(`wait ${sender}`);
        else events.push(`sent ${sender}`, `succeeded ${sender}`);
      }
      pending.push({id: sender, source: step});
    }
  }
  if (!failed) events.push('flush 0');
  return {events, decisions, delivered, status: failed ? 2 : 0};
}

function parse(steps) {
  const actions = steps.replace('c', '');
  const sources = [...actions].filter(step => step !== 'r');
  const received = actions.length - sources.length;
  const cut = steps.includes('c') ? steps.indexOf('c') : actions.length;
  return {actions, sources, received, program: `./${actions[1] === 'r' ? 'early' : 'late'}${cut}`};
}

function channel({steps, failures}, script) {
  const {sources, program} = parse(steps);
  const inputs = sources.map(source => failures.includes(source) ? '0' : '1');
  const dir = mkdtempSync('schedule-');
  const path = `${dir}/events`;
  try {
    if (script) writeFileSync(path, `${script.join('\n')}\ncomplete\n`, {flag: 'wx'});
    const mode = script ? 'GILT_TASK_REPLAY' : 'GILT_TASK_RECORD';
    const run = spawnSync(program, [...sources, ...inputs], {
      env: {...process.env, [mode]: path}, encoding: 'utf8', timeout: 3000,
    });
    if (run.error) throw run.error;
    if (!script) run.events = readFileSync(path, 'utf8').trimEnd().split('\n');
    return run;
  } finally {
    rmSync(dir, {recursive: true});
  }
}

function record(schedule, limit) {
  const run = channel(schedule);
  const events = run.events;
  const complete = events.pop() === 'complete' && events.length < limit;
  const delivered = run.stdout.trimEnd().split('\n').filter(Boolean);
  return {events: events.slice(0, limit), complete, delivered, status: run.status};
}

export function replay(create, trace) {
  const {schedule, events, complete, delivered} = trace;
  const {actions} = parse(schedule.steps);
  if (!complete || !Array.isArray(delivered) || !['12rr', '21rr', '1r2r', '2r1r'].includes(actions) ||
      !['', '1', '2', '12'].includes(schedule.failures) || events.length < model(schedule).events.length) {
    return {status: 'incomplete', reason: 'trace'};
  }
  const run = channel(schedule, events);
  if (run.status !== trace.status) return {status: 'diverged', reason: run.stderr};
  return check(create, schedule, trace);
}

function check(create, schedule, recording) {
  const {steps, failures} = schedule;
  const {events, complete} = recording;
  const trace = {schedule, events, complete, delivered: recording.delivered, status: recording.status};
  if (!complete) return {status: 'incomplete', reason: 'trace', trace};
  const {sources} = parse(steps);
  const delivered = recording.delivered;
  const expected = model(schedule);
  if (recording.status !== expected.status || !isDeepStrictEqual(events, expected.events) ||
      !isDeepStrictEqual(delivered, expected.delivered)) {
    return {status: 'counterexample', trace, expected: expected.events, delivered};
  }
  const publications = [];
  const search = create(pair => publications.push([...pair]));
  const ticket = search.start();
  let index = 0;
  for (const [step, action] of [...steps].entries()) {
    if (action !== 'r' && action !== 'c') continue;
    const source = action === 'r' ? sources.shift() : null;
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
  const outcomes = new Map();
  const incomplete = reason => ({status: 'incomplete', reason, checked});
  if (limits.queue < 1) return incomplete('queue');
  const queue = [''];
  while (queue.length) {
    const steps = queue.pop();
    const remaining = [...'12c'].filter(action => !steps.includes(action));
    const {sources, received} = parse(steps);
    if (received === 2) {
      for (const failures of ['', '1', '2', '12']) {
        if (checked.length >= limits.schedules) return incomplete('schedules');
        const schedule = {steps, failures};
        const recording = record(schedule, limits.trace);
        const result = check(create, schedule, recording);
        if (result.status !== 'matched') return {...result, checked};
        outcomes.set(`${steps}:${failures}`, recording.events
          .filter(event => /^(succeeded|cancelled|failed|expired) /.test(event))
          .sort((a, b) => Number(a.split(' ')[1]) - Number(b.split(' ')[1])));
        checked.push(schedule);
      }
    }
    if (received < sources.length) remaining.push('r');
    for (const action of remaining) {
      if (steps.length >= limits.steps) return incomplete('steps');
      if (queue.length >= limits.queue) return incomplete('queue');
      queue.push(steps + action);
    }
  }
  return {status: 'complete', checked, outcomes};
}
