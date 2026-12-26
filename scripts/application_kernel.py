#!/usr/bin/env python3
"""Native validation of observable account and identity-history transitions."""
import argparse
import hashlib
import json
from pathlib import Path
import random
import re
import tempfile

from accounts_kernel import MAX, transition as account_transition
from calibration_sandbox import probe, run


def transition(state, request):
    accounts, history = state
    identity, debit, credit, ledger, amount = request
    if identity == 0:
        return state, 11
    existing = next((old for old in history if old[0] == identity), None)
    if existing is not None:
        for index, code in [(1, 7), (2, 8), (3, 9), (4, 10)]:
            if existing[index] != request[index]:
                return state, code
        return state, 6
    next_accounts, code = account_transition(accounts, [debit, credit, ledger, amount])
    if code:
        return state, code
    return (next_accounts, history + [list(request)]), 0


def corpus():
    traces = []
    # Every field conflict, including a changed endpoint that would fail admission.
    state = [[1, 0, 100], [1, 0, 0], [1, 0, 0]]
    original = [1, 0, 1, 1, 70]
    requests = [original, [2, 1, 2, 1, 60], original]
    for index in range(1, 5):
        changed = original.copy()
        changed[index] = 99
        requests.append(changed)
    requests += [[0, 0, 1, 1, 0], [MAX, 2, 0, 1, 10], [MAX, 2, 0, 1, 10]]
    traces.append((state, requests))
    # Failed identities remain reusable; zero transfers still create history.
    traces.append(([[1, 0, 10], [1, 0, 0], [1, 0, 0]], [
        [1, 1, 2, 1, 5], [2, 0, 1, 1, 10], [1, 1, 2, 1, 5],
        [1, 1, 2, 1, 5], [3, 2, 0, 1, 0], [3, 2, 0, 1, 0]]))
    traces.append(([[1, 0, MAX], [1, 0, 0]], [
        [1, 0, 1, 1, MAX], [2, 1, 0, 1, 1], [1, 0, 1, 1, MAX]]))
    rng = random.Random(20261019)
    for _ in range(200):
        accounts = []
        for _ in range(rng.randrange(2, 7)):
            credits = rng.choice([0, 1, 20, MAX-1, MAX])
            accounts.append([rng.choice([1, 1, 2]), rng.choice([0, credits]), credits])
        requests = []
        for i in range(25):
            if requests and rng.randrange(3) == 0:
                request = rng.choice(requests).copy()
                if rng.randrange(2):
                    request[rng.randrange(1, 5)] = rng.choice([0, 1, 9])
            else:
                request = [rng.choice([0, i+1, MAX]), rng.randrange(len(accounts)+1),
                           rng.randrange(len(accounts)+1), rng.choice([1, 2]),
                           rng.choice([0, 1, 2, 20, MAX-1, MAX])]
            requests.append(request)
        traces.append((accounts, requests))
    return traces


DRIVER = r'''
fn main() {
    use std::io::BufRead;
    for line in std::io::stdin().lock().lines() {
        let line = line.unwrap();
        let mut p = line.split_whitespace();
        let n: usize = p.next().unwrap().parse().unwrap();
        let mut accounts = Vec::new();
        for _ in 0..n {
            let a = Account { ledger: p.next().unwrap().parse().unwrap(),
                debits: p.next().unwrap().parse().unwrap(), credits: p.next().unwrap().parse().unwrap() };
            assert!(a.debits <= a.credits);
            accounts.push(a);
        }
        let mut s = State { accounts, history: Vec::new() };
        let count: usize = p.next().unwrap().parse().unwrap();
        for _ in 0..count {
            let request = Request { id: p.next().unwrap().parse().unwrap(), transfer: Transfer {
                debit: p.next().unwrap().parse().unwrap(), credit: p.next().unwrap().parse().unwrap(),
                ledger: p.next().unwrap().parse().unwrap(), amount: p.next().unwrap().parse().unwrap() } };
            let (next, code) = apply(s, request);
            print!("{} {}", code, next.accounts.len());
            for a in &next.accounts { print!(" {} {} {}", a.ledger, a.debits, a.credits); }
            print!(" {}", next.history.len());
            for h in &next.history { print!(" {} {} {} {} {}", h.id, h.transfer.debit,
                h.transfer.credit, h.transfer.ledger, h.transfer.amount); }
            println!();
            s = next;
        }
        assert!(p.next().is_none());
    }
}
'''


def encode(traces):
    lines, expected = [], []
    for accounts, requests in traces:
        tokens = [len(accounts)] + [v for a in accounts for v in a] + [len(requests)]
        state = (accounts, [])
        for request in requests:
            tokens.extend(request)
            state, code = transition(state, request)
            current, history = state
            expected.append([code, len(current)] + [v for a in current for v in a]
                            + [len(history)] + [v for h in history for v in h])
        lines.append(' '.join(map(str, tokens)))
    return '\n'.join(lines)+'\n', expected


def evaluate(args, arm, source, stdin, expected, destination):
    destination.mkdir()
    (destination/'source.rs').write_text(source)
    dependency = 'accounts'+('_rust' if arm == 'rust' else '')+'.rs'
    base = Path('examples/verus', dependency).read_text()
    (destination/dependency).write_text(base)
    with tempfile.TemporaryDirectory(prefix='application-', dir='/tmp/opencode') as directory:
        work = Path(directory)
        (work/dependency).write_text(base)
        assert source.count('fn main() {}') == 1
        (work/'candidate.rs').write_text(source.replace('fn main() {}', DRIVER))
        command = (['/verus/rust_verify', '--compile', '--triggers-mode', 'silent'] if arm == 'verus'
                   else ['/toolchain/bin/rustc', '-C', 'overflow-checks=yes'])
        command += ['--edition=2021', '/work/candidate.rs', '-o', '/work/program']
        build = run(work, command, args.toolchain, args.verus)
        (destination/'build.json').write_text(json.dumps(build, indent=2))
        if build['exit']:
            text = build['stdout']+build['stderr']
            return {'compiled': False, 'passed': False,
                    'proof_rejected': any(marker in text for marker in (
                        'postcondition not satisfied', 'assertion failed',
                        'invariant not satisfied'))}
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


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--out', type=Path, required=True)
    parser.add_argument('--verus', type=Path, required=True)
    parser.add_argument('--toolchain', type=Path, required=True)
    args = parser.parse_args()
    args.out.mkdir(parents=True, exist_ok=False)
    (args.out/'sandbox.json').write_text(json.dumps(probe(args.toolchain, args.verus), indent=2))
    traces = corpus()
    stdin, expected = encode(traces)
    (args.out/'traces.json').write_text(json.dumps(traces, indent=2))
    results, sources = [], {}
    mutations = [('forget-history', 'history.push(request);', 'let _ = request;'),
                 ('skip-amount-conflict', 'old.transfer.amount != new.transfer.amount',
                  'old.transfer.amount != old.transfer.amount'),
                 ('ignore-identity', 'if history[i].id == id {', 'if false {')]
    for arm in ('rust', 'verus'):
        path = Path('examples/verus/application'+('_rust' if arm == 'rust' else '')+'.rs')
        source = path.read_text()
        sources[str(path)] = hashlib.sha256(source.encode()).hexdigest()
        result = evaluate(args, arm, source, stdin, expected, args.out/f'reference-{arm}')
        assert result['passed'], (arm, result)
        results.append({'arm': arm, 'case': 'reference', **result})
        for name, before, after in mutations:
            assert source.count(before) == (2 if arm == 'verus' and name == 'skip-amount-conflict' else 1)
            prefix, suffix = source.rsplit(before, 1)
            result = evaluate(args, arm, prefix + after + suffix, stdin, expected,
                              args.out/f'{name}-{arm}')
            assert not result['passed'], (arm, name)
            assert result.get('proof_rejected') if arm == 'verus' else result['compiled']
            results.append({'arm': arm, 'case': name, **result})
    for path in ['scripts/application_kernel.py', 'scripts/accounts_kernel.py',
                 'scripts/calibration_sandbox.py', 'examples/verus/accounts.rs',
                 'examples/verus/accounts_rust.rs', 'benchmarks/application-v2/SEMANTICS.md']:
        sources[path] = hashlib.sha256(Path(path).read_bytes()).hexdigest()
    report = {'kind': 'retry reference validation, not solver trials', 'traces': len(traces),
              'snapshots': len(expected), 'sources': sources, 'results': results}
    (args.out/'summary.json').write_text(json.dumps(report, indent=2)+'\n')
    print(json.dumps(report, indent=2))


if __name__ == '__main__':
    main()
