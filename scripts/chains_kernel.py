#!/usr/bin/env python3
"""Chain-scoped transaction oracle and Rust/Verus native evidence runner."""
import argparse
import hashlib
import json
from pathlib import Path
import random
import re
import tempfile

from application_kernel import transition, corpus as retry_corpus
from calibration_sandbox import probe, run


def process(state, events):
    codes = []
    start = 0
    while start < len(events):
        end = start
        while end < len(events) and events[end][1]:
            end += 1
        if end == len(events):
            return state, codes + [12]*(end-start-1) + [13]
        end += 1
        tentative = state
        local = []
        for i in range(start, end):
            tentative, code = transition(tentative, events[i][0])
            if code not in (0, 6):
                local = [12]*(end-start)
                local[i-start] = code
                break
            local.append(code)
        else:
            state = tentative
        codes.extend(local)
        start = end
    return state, codes


def corpus():
    base = [[1, 0, 100], [1, 0, 0], [1, 0, 0], [2, 0, 7]]
    traces = [(base, [
        [([1, 0, 1, 1, 80], True), ([2, 1, 2, 1, 81], False),
         ([3, 0, 2, 1, 90], False)],
        [([1, 0, 1, 1, 10], False)],
        [([3, 0, 2, 1, 90], True), ([4, 2, 1, 1, 30], False)],
        [([5, 1, 0, 1, 1], True)], [],
    ]), (base, [
        [([1, 0, 1, 1, 90], True), ([2, 1, 2, 1, 80], False)],
        [([1, 0, 1, 1, 90], True), ([3, 2, 0, 1, 80], False)],
        [([1, 0, 1, 1, 91], True), ([4, 0, 2, 1, 0], False)],
        [([4, 0, 2, 1, 0], False), ([5, 0, 2, 1, 0], True),
         ([6, 0, 2, 1, 0], True)],
    ])]
    rng = random.Random(20261020)
    for accounts, requests in retry_corpus():
        batches = []
        for offset in range(0, len(requests), 5):
            batch = [(request, bool(rng.randrange(2))) for request in requests[offset:offset+5]]
            batches.append(batch)
        traces.append((accounts, batches))
    # Chain identities overlap on purpose: rollback must discard tentative IDs.
    for failure in range(6):
        events = [([i+1, i % 2, (i+1) % 2, 1, 1], i < 5) for i in range(6)]
        events[failure][0][4] = 1000
        traces.append(([[1, 0, 10], [1, 0, 10]], [events,
                       [([1, 0, 1, 1, 1], False), ([2, 1, 0, 1, 1], False)]]))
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
            let n: usize = p.next().unwrap().parse().unwrap();
            let mut events = Vec::new();
            for _ in 0..n {
                let request = Request { id: p.next().unwrap().parse().unwrap(), transfer: Transfer {
                    debit: p.next().unwrap().parse().unwrap(), credit: p.next().unwrap().parse().unwrap(),
                    ledger: p.next().unwrap().parse().unwrap(), amount: p.next().unwrap().parse().unwrap() } };
                let linked: u8 = p.next().unwrap().parse().unwrap();
                assert!(linked <= 1);
                events.push(Event { request, linked: linked == 1 });
            }
            let (next, codes) = process(s, &events);
            print!("{}", codes.len());
            for code in &codes { print!(" {}", code); }
            print!(" {}", next.accounts.len());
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
    for accounts, batches in traces:
        tokens = [len(accounts)] + [v for a in accounts for v in a] + [len(batches)]
        state = (accounts, [])
        for events in batches:
            tokens.append(len(events))
            for request, linked in events:
                tokens.extend(request)
                tokens.append(int(linked))
            state, codes = process(state, events)
            current, history = state
            expected.append([len(codes)] + codes + [len(current)] + [v for a in current for v in a]
                            + [len(history)] + [v for h in history for v in h])
        lines.append(' '.join(map(str, tokens)))
    return '\n'.join(lines)+'\n', expected


def evaluate(args, arm, source, stdin, expected, destination):
    destination.mkdir()
    (destination/'source.rs').write_text(source)
    dependencies = ['accounts'+('_rust' if arm == 'rust' else '')+'.rs',
                    'application'+('_rust' if arm == 'rust' else '')+'.rs']
    with tempfile.TemporaryDirectory(prefix='chains-', dir='/tmp/opencode') as directory:
        work = Path(directory)
        for dependency in dependencies:
            base = Path('examples/verus', dependency).read_text()
            (destination/dependency).write_text(base)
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
                        'postcondition not satisfied', 'assertion failed', 'invariant not satisfied'))}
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
    mutations = [('leak-tentative-state', 'return (s, failed);', 'return (next, failed);'),
                 ('replay-fails-chain', 'if code != 0 && code != 6 {', 'if code != 0 {'),
                 ('execute-open-chain', 'if events[end - 1].linked {', 'if false {'),
                 ('wrong-boundary', 'if !events[i].linked {', 'if events[i].linked {'),
                 ('hide-first-error', 'result.push(if i == failure { code } else { 12 });',
                  'result.push(12);')]
    for arm in ('rust', 'verus'):
        path = Path('examples/verus/chains'+('_rust' if arm == 'rust' else '')+'.rs')
        source = path.read_text()
        sources[str(path)] = hashlib.sha256(source.encode()).hexdigest()
        result = evaluate(args, arm, source, stdin, expected, args.out/f'reference-{arm}')
        assert result['passed'], (arm, result)
        results.append({'arm': arm, 'case': 'reference', **result})
        for name, before, after in mutations:
            # Specs use Seq indexing without usize, so the executable branch is last.
            assert before in source
            prefix, suffix = source.rsplit(before, 1)
            result = evaluate(args, arm, prefix + after + suffix, stdin, expected,
                              args.out/f'{name}-{arm}')
            assert not result['passed'], (arm, name)
            assert result.get('proof_rejected') if arm == 'verus' else result['compiled']
            results.append({'arm': arm, 'case': name, **result})
    for path in ['scripts/chains_kernel.py', 'scripts/application_kernel.py',
                 'scripts/accounts_kernel.py', 'scripts/calibration_sandbox.py',
                 'examples/verus/accounts.rs', 'examples/verus/accounts_rust.rs',
                 'examples/verus/application.rs', 'examples/verus/application_rust.rs',
                 'benchmarks/application-v2/SEMANTICS.md']:
        sources[path] = hashlib.sha256(Path(path).read_bytes()).hexdigest()
    report = {'kind': 'chain reference validation, not solver trials', 'traces': len(traces),
              'snapshots': len(expected), 'sources': sources, 'results': results}
    (args.out/'summary.json').write_text(json.dumps(report, indent=2)+'\n')
    print(json.dumps(report, indent=2))


if __name__ == '__main__':
    main()
