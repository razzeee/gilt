#!/usr/bin/env python3
"""Validate a multi-account baseline, not an agent-productivity experiment."""
import argparse
import hashlib
import json
from pathlib import Path
import random
import re
import tempfile

from calibration_sandbox import probe, run

MAX = (1 << 128) - 1


def transition(accounts, transfer):
    """Host oracle: mathematical candidate deltas, then prioritized admission."""
    debit, credit, ledger, amount = transfer
    assert 0 <= amount <= MAX
    assert all(0 <= d <= c <= MAX for _, d, c in accounts)
    if not (0 <= debit < len(accounts) and 0 <= credit < len(accounts)):
        return accounts, 1
    if debit == credit:
        return accounts, 2
    if any(accounts[i][0] != ledger for i in (debit, credit)):
        return accounts, 3
    candidate = [list(a) for a in accounts]
    candidate[debit][1] += amount
    candidate[credit][2] += amount
    if candidate[debit][1] > candidate[debit][2]:
        return accounts, 4
    if candidate[credit][2] > MAX:
        return accounts, 5
    assert sum(c-d for _, d, c in candidate) == sum(c-d for _, d, c in accounts)
    assert all(candidate[i] == list(accounts[i]) for i in range(len(accounts)) if i not in (debit, credit))
    return candidate, 0


def corpus():
    traces = []
    # Exhaust small counters, endpoint identity/missing endpoints, and two ledgers.
    for credits in range(4):
        for debits in range(credits + 1):
            for debit in range(4):
                for credit in range(4):
                    for amount in range(5):
                        traces.append(([[1, debits, credits], [1, 0, 2], [2, 0, 1]],
                                       [[debit, credit, 1, amount]]))
    traces += [([], [[0, 1, 1, 0]]),
               ([[1, 0, MAX], [1, 0, MAX], [1, 0, 0]],
                [[0, 1, 1, 1], [0, 2, 1, MAX], [2, 0, 1, 1], [2, 2, 1, 0]])]
    rng = random.Random(20261018)
    for _ in range(150):
        accounts = []
        for _ in range(rng.randrange(2, 9)):
            credits = rng.choice([0, 1, 10, MAX-1, MAX])
            accounts.append([rng.choice([1, 1, 2]), rng.choice([0, credits]), credits])
        requests = [[rng.randrange(len(accounts)+1), rng.randrange(len(accounts)+1),
                     rng.choice([1, 2]), rng.choice([0, 1, 2, 10, MAX-1, MAX])]
                    for _ in range(20)]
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
            let a = Account {
                ledger: p.next().unwrap().parse().unwrap(),
                debits: p.next().unwrap().parse().unwrap(),
                credits: p.next().unwrap().parse().unwrap(),
            };
            assert!(a.debits <= a.credits);
            accounts.push(a);
        }
        let count: usize = p.next().unwrap().parse().unwrap();
        for _ in 0..count {
            let t = Transfer {
                debit: p.next().unwrap().parse().unwrap(),
                credit: p.next().unwrap().parse().unwrap(),
                ledger: p.next().unwrap().parse().unwrap(),
                amount: p.next().unwrap().parse().unwrap(),
            };
            let (next, code) = apply(accounts, t);
            print!("{}", code);
            for a in &next { print!(" {} {} {}", a.ledger, a.debits, a.credits); }
            println!();
            accounts = next;
        }
        assert!(p.next().is_none());
    }
}
'''


def encode(traces):
    lines, expected = [], []
    for initial, requests in traces:
        tokens = [len(initial)] + [v for a in initial for v in a] + [len(requests)]
        state = initial
        for request in requests:
            tokens.extend(request)
            state, code = transition(state, request)
            expected.append([code] + [v for a in state for v in a])
        lines.append(' '.join(map(str, tokens)))
    return '\n'.join(lines)+'\n', expected


def evaluate(args, arm, source, stdin, expected, destination):
    destination.mkdir()
    (destination/'source.rs').write_text(source)
    with tempfile.TemporaryDirectory(prefix='accounts-', dir='/tmp/opencode') as directory:
        work = Path(directory)
        assert source.count('fn main() {}') == 1
        (work/'candidate.rs').write_text(source.replace('fn main() {}', DRIVER))
        command = (['/verus/rust_verify', '--compile'] if arm == 'verus'
                   else ['/toolchain/bin/rustc', '-C', 'overflow-checks=yes'])
        command += ['--edition=2021', '/work/candidate.rs', '-o', '/work/program']
        build = run(work, command, args.toolchain, args.verus)
        (destination/'build.json').write_text(json.dumps(build, indent=2))
        if build['exit']:
            return {'compiled': False, 'passed': False, 'proof': False if arm == 'verus' else None}
        proof = bool(re.search(r'verification results:: \d+ verified, 0 errors', build['stdout']+build['stderr']))
        if arm == 'verus' and not proof:
            raise RuntimeError('missing verifier success marker')
        execution = run(work, ['/work/program'], args.toolchain, args.verus, stdin=stdin, timeout=10)
        (destination/'execution.json').write_text(json.dumps(execution, indent=2))
    try:
        actual = [list(map(int, line.split())) for line in execution['stdout'].splitlines()]
    except ValueError:
        actual = []
    return {'compiled': True, 'passed': execution['exit'] == 0 and actual == expected,
            'proof': proof if arm == 'verus' else None, 'snapshots': len(expected)}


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
    results = []
    sources = {}
    mutations = [('alias-success', 'return (accounts, 2);', 'return (accounts, 0);'),
                 ('lost-credit', 'credits: accounts[t.credit].credits + t.amount',
                  'credits: accounts[t.credit].credits'),
                 ('exact-funds-rejected', 't.amount > accounts[t.debit].credits - accounts[t.debit].debits',
                  't.amount >= accounts[t.debit].credits - accounts[t.debit].debits')]
    for arm in ('rust', 'verus'):
        path = Path('examples/verus/accounts'+('_rust' if arm == 'rust' else '')+'.rs')
        source = path.read_text()
        sources[str(path)] = hashlib.sha256(source.encode()).hexdigest()
        result = evaluate(args, arm, source, stdin, expected, args.out/f'reference-{arm}')
        assert result['passed'], (arm, result)
        results.append({'arm': arm, 'case': 'reference', **result})
        for name, before, after in mutations:
            assert source.count(before) == 1
            result = evaluate(args, arm, source.replace(before, after), stdin, expected,
                              args.out/f'{name}-{arm}')
            assert not result['passed'], (arm, name)
            assert not result['compiled'] if arm == 'verus' else result['compiled']
            results.append({'arm': arm, 'case': name, **result})
    for path in ['scripts/accounts_kernel.py', 'scripts/calibration_sandbox.py',
                 'benchmarks/application-v2/kernel-scope.md']:
        sources[path] = hashlib.sha256(Path(path).read_bytes()).hexdigest()
    report = {'kind': 'reference validation, not solver trials', 'traces': len(traces),
              'snapshots': len(expected), 'sources': sources, 'results': results}
    (args.out/'summary.json').write_text(json.dumps(report, indent=2)+'\n')
    print(json.dumps(report, indent=2))


if __name__ == '__main__':
    main()
