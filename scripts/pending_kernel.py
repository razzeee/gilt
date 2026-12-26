#!/usr/bin/env python3
"""Pending lifecycle plus chain integration: complete observable-state grading."""
import argparse
import hashlib
import json
from pathlib import Path
import random
import re
import tempfile

from accounts_kernel import MAX
from calibration_sandbox import probe, run
from specialize_chains import specialize


def totals(state):
    accounts, history, status = state
    outgoing, incoming = [0]*len(accounts), [0]*len(accounts)
    for request, resolved in zip(history, status):
        if request[1] == 1 and resolved == 0:
            outgoing[request[3]] += request[6]
            incoming[request[4]] += request[6]
    return outgoing, incoming


def valid(state):
    accounts, history, status = state
    if len(history) != len(status) or len({r[0] for r in history}) != len(history):
        return False
    for request, flag in zip(history, status):
        identity, kind, pending, debit, credit, ledger, amount = request
        if identity == 0 or kind not in (0, 1, 2, 3):
            return False
        if kind == 1:
            if not (0 <= debit < len(accounts) and 0 <= credit < len(accounts) and debit != credit):
                return False
            if accounts[debit][0] != ledger or accounts[credit][0] != ledger or flag not in (0, 2, 3):
                return False
        elif flag != 1:
            return False
    outgoing, incoming = totals(state)
    return all(0 <= d <= c <= MAX and 0 <= outgoing[i] <= c-d and 0 <= incoming[i] <= MAX-c
               for i, (_, d, c) in enumerate(accounts))


def transition(state, request):
    assert valid(state)
    accounts, history, status = state
    identity, kind, pending_id, debit, credit, ledger, amount = request
    if identity == 0:
        return state, 11
    existing = next((old for old in history if old[0] == identity), None)
    if existing is not None:
        for index, code in [(1, 14), (2, 15), (3, 7), (4, 8), (5, 9), (6, 10)]:
            if existing[index] != request[index]:
                return state, code
        return state, 6
    if kind not in (0, 1, 2, 3):
        return state, 16
    next_status = list(status)
    if kind in (0, 1):
        if pending_id != 0:
            return state, 22
        if not (0 <= debit < len(accounts) and 0 <= credit < len(accounts)):
            return state, 1
        if debit == credit:
            return state, 2
        if any(accounts[i][0] != ledger for i in (debit, credit)):
            return state, 3
        outgoing, incoming = totals(state)
        if accounts[debit][1] + outgoing[debit] + amount > accounts[debit][2]:
            return state, 4
        if accounts[credit][2] + incoming[credit] + amount > MAX:
            return state, 5
    else:
        index = next((i for i, old in enumerate(history) if old[0] == pending_id), None)
        if index is None:
            return state, 17
        old = history[index]
        if old[1] != 1:
            return state, 18
        if status[index] != 0:
            return state, 19
        if (debit, credit, ledger) != (0, 0, 0):
            return state, 21
        if kind == 3 and amount != 0:
            return state, 20
        if kind == 2 and amount != MAX and amount > old[6]:
            return state, 20
        debit, credit, ledger = old[3:6]
        amount = (old[6] if amount == MAX else amount) if kind == 2 else 0
        next_status[index] = kind
    next_accounts = [list(a) for a in accounts]
    if kind in (0, 2):
        next_accounts[debit][1] += amount
        next_accounts[credit][2] += amount
    result = (next_accounts, history + [list(request)], next_status + [0 if kind == 1 else 1])
    assert valid(result)
    assert sum(c-d for _, d, c in accounts) == sum(c-d for _, d, c in next_accounts)
    return result, 0


def process(state, events):
    # Grade complete candidate chains, retaining only the first failing code.
    # The native engine instead stops execution at its first failure.
    boundaries = [i+1 for i, (_, linked) in enumerate(events) if not linked]
    start, results = 0, []
    for end in boundaries:
        candidate, codes = state, []
        for request, _ in events[start:end]:
            candidate, code = transition(candidate, request)
            codes.append(code)
        failure = next((i for i, code in enumerate(codes) if code not in (0, 6)), None)
        if failure is None:
            state = candidate
            results.extend(codes)
        else:
            results.extend(code if i == failure else 12 for i, code in enumerate(codes))
        start = end
    if start < len(events):
        results.extend([12]*(len(events)-start-1) + [13])
    return state, results


def corpus():
    traces = []
    # Vary full/partial/zero posting and ensure remainder is available afterward.
    for reserve in [0, 1, 10, MAX]:
        for posted in sorted({0, reserve, reserve//2, MAX}):
            accounts = [[1, 0, MAX], [1, 0, 0], [1, 0, 0]]
            creation = [1, 1, 0, 0, 1, 1, reserve]
            resolution = [2, 2, 1, 0, 0, 0, posted]
            batches = [[(creation, False)], [(resolution, False)], [(resolution, False)],
                       [([3, 3, 1, 0, 0, 0, 0], False)],
                       [([4, 0, 0, 0, 2, 1, MAX-(reserve if posted == MAX else posted)], False)]]
            traces.append((accounts, batches))
    # Failed chain must undo terminal metadata, as well as posted counters/history.
    accounts = [[1, 0, 100], [1, 0, 0], [1, 0, 0]]
    creation = [1, 1, 0, 0, 1, 1, 80]
    traces.append((accounts, [[(creation, False)],
        [([2, 2, 1, 0, 0, 0, 30], True), ([3, 0, 0, 1, 2, 1, 31], False)],
        [([2, 3, 1, 0, 0, 0, 0], False)], [([2, 3, 1, 0, 0, 0, 0], False)],
        [([4, 2, 1, 0, 0, 0, 80], False)]]))
    traces.append((accounts, [[(creation, True), ([2, 0, 0, 0, 2, 1, 21], False)],
        [(creation, False)], [([3, 1, 0, 0, 2, 1, 21], False)],
        [([4, 0, 0, 1, 2, 1, 1], False)], [([5, 3, 1, 0, 0, 0, 0], False)],
        [([6, 0, 0, 0, 2, 1, 100], False)]]))
    # Incoming reservations protect the full-width credit counter.
    traces.append(([[1, 0, MAX], [1, 0, MAX-10], [1, 0, 100]], [
        [([1, 1, 0, 0, 1, 1, 10], False)], [([2, 0, 0, 2, 1, 1, 1], False)],
        [([3, 1, 0, 2, 1, 1, 1], False)], [([4, 2, 1, 0, 0, 0, MAX], False)]]))
    # Every conflict field on a retained identity and malformed resolution inputs.
    requests = [creation]
    for field in range(1, 7):
        conflict = creation.copy()
        conflict[field] = 9
        requests.append(conflict)
    requests += [[10, 2, 77, 0, 0, 0, 1], [11, 2, 1, 1, 0, 0, 1],
                 [12, 2, 1, 0, 0, 0, 81], [13, 3, 1, 0, 0, 0, 1],
                 [14, 4, 0, 0, 1, 1, 0], [15, 0, 9, 0, 1, 1, 0]]
    traces.append((accounts, [[(request, False)] for request in requests]))
    rng = random.Random(20261021)
    for _ in range(120):
        accounts = [[1, 0, rng.choice([10, 100, MAX])], [1, 0, 0],
                    [rng.choice([1, 2]), 0, rng.choice([0, 10, MAX])]]
        requests = []
        for i in range(30):
            if requests and rng.randrange(5) == 0:
                request = rng.choice(requests).copy()
                if rng.randrange(2):
                    request[rng.randrange(1, 7)] = rng.randrange(4)
            else:
                kind = rng.choice([0, 1, 1, 2, 3])
                if kind < 2:
                    request = [i+1, kind, 0, rng.randrange(3), rng.randrange(3), 1,
                               rng.choice([0, 1, 5, 10, 100, MAX])]
                else:
                    request = [i+1, kind, rng.randrange(1, i+2), 0, 0, 0,
                               rng.choice([0, 1, MAX]) if kind == 2 else 0]
            requests.append(request)
        traces.append((accounts, [[(r, bool(rng.randrange(3) == 0)) for r in requests[i:i+3]]
                                  for i in range(0, len(requests), 3)]))
    return traces


DRIVER = r'''
fn main() {
    use std::io::BufRead;
    for line in std::io::stdin().lock().lines() {
        let line = line.unwrap(); let mut p = line.split_whitespace();
        let n: usize = p.next().unwrap().parse().unwrap();
        let mut accounts = Vec::new();
        for _ in 0..n {
            let a = Account { ledger: p.next().unwrap().parse().unwrap(),
                debits: p.next().unwrap().parse().unwrap(), credits: p.next().unwrap().parse().unwrap() };
            assert!(a.debits <= a.credits); accounts.push(a);
        }
        let mut s = State { accounts, history: Vec::new(), status: Vec::new() };
        let count: usize = p.next().unwrap().parse().unwrap();
        for _ in 0..count {
            let n: usize = p.next().unwrap().parse().unwrap(); let mut events = Vec::new();
            for _ in 0..n {
                let request = Request { id: p.next().unwrap().parse().unwrap(),
                    kind: p.next().unwrap().parse().unwrap(), pending_id: p.next().unwrap().parse().unwrap(),
                    transfer: Transfer { debit: p.next().unwrap().parse().unwrap(),
                        credit: p.next().unwrap().parse().unwrap(), ledger: p.next().unwrap().parse().unwrap(),
                        amount: p.next().unwrap().parse().unwrap() } };
                let linked: u8 = p.next().unwrap().parse().unwrap(); assert!(linked <= 1);
                events.push(Event { request, linked: linked == 1 });
            }
            let (next, codes) = process(s, &events);
            print!("{}", codes.len()); for code in &codes { print!(" {}", code); }
            print!(" {}", next.accounts.len());
            for (i, a) in next.accounts.iter().enumerate() {
                print!(" {} {} {} {} {}", a.ledger, a.debits, a.credits,
                    application::reservation_total(&next, i, true), application::reservation_total(&next, i, false));
            }
            print!(" {}", next.history.len());
            for h in &next.history { print!(" {} {} {} {} {} {} {}", h.id, h.kind, h.pending_id,
                h.transfer.debit, h.transfer.credit, h.transfer.ledger, h.transfer.amount); }
            print!(" {}", next.status.len()); for flag in &next.status { print!(" {}", flag); }
            println!(); s = next;
        }
        assert!(p.next().is_none());
    }
}
'''


def snapshot(state, codes):
    accounts, history, status = state
    outgoing, incoming = totals(state)
    return ([len(codes)] + codes + [len(accounts)]
            + [value for i, a in enumerate(accounts) for value in [*a, outgoing[i], incoming[i]]]
            + [len(history)] + [value for h in history for value in h] + [len(status)] + status)


def encode(traces):
    lines, expected = [], []
    for accounts, batches in traces:
        tokens = [len(accounts)] + [v for a in accounts for v in a] + [len(batches)]
        state = (accounts, [], [])
        for events in batches:
            tokens.append(len(events))
            for request, linked in events:
                tokens.extend(request); tokens.append(int(linked))
            state, codes = process(state, events)
            expected.append(snapshot(state, codes))
        lines.append(' '.join(map(str, tokens)))
    return '\n'.join(lines)+'\n', expected


def evaluate(args, arm, kernel, chain, stdin, expected, destination):
    destination.mkdir()
    suffix = '_rust' if arm == 'rust' else ''
    files = {'source.rs': chain, f'pending{suffix}.rs': kernel,
             f'accounts{suffix}.rs': Path(f'examples/verus/accounts{suffix}.rs').read_text()}
    with tempfile.TemporaryDirectory(prefix='pending-', dir='/tmp/opencode') as directory:
        work = Path(directory)
        for name, source in files.items():
            (destination/name).write_text(source)
            (work/name).write_text(source.replace('fn main() {}', DRIVER) if name == 'source.rs' else source)
        command = (['/verus/rust_verify', '--compile', '--triggers-mode', 'silent'] if arm == 'verus'
                   else ['/toolchain/bin/rustc', '-C', 'overflow-checks=yes'])
        command += ['--edition=2021', '/work/source.rs', '-o', '/work/program']
        build = run(work, command, args.toolchain, args.verus)
        (destination/'build.json').write_text(json.dumps(build, indent=2))
        if build['exit']:
            text = build['stdout']+build['stderr']
            return {'compiled': False, 'passed': False, 'proof_rejected': any(marker in text for marker in (
                'postcondition not satisfied', 'assertion failed', 'invariant not satisfied',
                'possible arithmetic underflow/overflow', 'precondition not satisfied'))}
        if arm == 'verus' and not re.search(r'verification results:: \d+ verified, 0 errors', build['stdout']+build['stderr']):
            raise RuntimeError('missing verifier success marker')
        execution = run(work, ['/work/program'], args.toolchain, args.verus, stdin=stdin, timeout=10)
        (destination/'execution.json').write_text(json.dumps(execution, indent=2))
    try:
        actual = [list(map(int, line.split())) for line in execution['stdout'].splitlines()]
    except ValueError:
        actual = []
    return {'compiled': True, 'passed': execution['exit'] == 0 and actual == expected,
            'proof': True if arm == 'verus' else None, 'snapshots': len(expected)}


def mutate_function(source, name, before, after):
    start = source.index(f'pub fn {name}(')
    index = source.index(before, start)
    return source[:index] + after + source[index+len(before):]


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--out', type=Path, required=True)
    parser.add_argument('--verus', type=Path, required=True)
    parser.add_argument('--toolchain', type=Path, required=True)
    args = parser.parse_args()
    args.out.mkdir(parents=True, exist_ok=False)
    (args.out/'sandbox.json').write_text(json.dumps(probe(args.toolchain, args.verus), indent=2))
    traces = corpus(); stdin, expected = encode(traces)
    (args.out/'traces.json').write_text(json.dumps(traces, indent=2))
    results, sources = [], {}
    mutations = [('ignore-outgoing', 'admission_code', 'let outgoing = reservation_total(s, t.debit, true);', 'let outgoing = 0;'),
                 ('ignore-incoming', 'admission_code', 'let incoming = reservation_total(s, t.credit, false);', 'let incoming = 0;'),
                 ('double-resolution', 'admission_code', 'if s.status[pending] != 0 { return 19; }', 'if false { return 19; }'),
                 ('zero-means-full', 'apply', 'else if request.transfer.amount == u128::MAX { pending.amount }',
                  'else if request.transfer.amount == 0 || request.transfer.amount == u128::MAX { pending.amount }')]
    for arm in ('rust', 'verus'):
        suffix = '_rust' if arm == 'rust' else ''
        path = Path(f'examples/verus/pending{suffix}.rs')
        kernel, chain = path.read_text(), specialize(arm)
        sources[str(path)] = hashlib.sha256(kernel.encode()).hexdigest()
        result = evaluate(args, arm, kernel, chain, stdin, expected, args.out/f'reference-{arm}')
        assert result['passed'], (arm, result)
        results.append({'arm': arm, 'case': 'reference', **result})
        variants = [(name, mutate_function(kernel, function, before, after), chain)
                    for name, function, before, after in mutations]
        status_set = 'status[index] = request.kind;' if arm == 'rust' else 'status.set(index, request.kind);'
        variants.append(('retain-reservation', mutate_function(kernel, 'apply', status_set, 'let _ = index;'), chain))
        variants.append(('leak-resolution-on-rollback', kernel,
                         mutate_function(chain, 'run_chain', 'return (s, failed);', 'return (next, failed);')))
        for name, changed, engine in variants:
            result = evaluate(args, arm, changed, engine, stdin, expected, args.out/f'{name}-{arm}')
            assert not result['passed'], (arm, name)
            assert result.get('proof_rejected') if arm == 'verus' else result['compiled']
            results.append({'arm': arm, 'case': name, **result})
    for path in ['scripts/pending_kernel.py', 'scripts/specialize_chains.py', 'scripts/calibration_sandbox.py',
                 'examples/verus/chains.rs', 'examples/verus/chains_rust.rs',
                 'examples/verus/accounts.rs', 'examples/verus/accounts_rust.rs',
                 'benchmarks/application-v2/PENDING.md', 'benchmarks/application-v2/SEMANTICS.md']:
        sources[path] = hashlib.sha256(Path(path).read_bytes()).hexdigest()
    report = {'kind': 'pending-and-chain reference validation, not solver trials', 'traces': len(traces),
              'snapshots': len(expected), 'sources': sources, 'results': results}
    (args.out/'summary.json').write_text(json.dumps(report, indent=2)+'\n')
    print(json.dumps(report, indent=2))


if __name__ == '__main__':
    main()
