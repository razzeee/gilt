#!/usr/bin/env python3
"""Broader proof discovery with protected versus authored contracts."""
import argparse
import fcntl
import json
from pathlib import Path
import re
import subprocess
import time

import broad_proof_tasks as tasks
import frame_benchmark as engine
from application_calibration import write
from application_changes import sha
from calibration import checked_body
from collect_proof_failures import classification, MODEL, FILES as SHARED
from model_transport import generate, sum_usage

FILES = list(dict.fromkeys(SHARED + ['scripts/broad_proof_trials.py', 'scripts/broad_proof_tasks.py',
                                    'benchmarks/broad-proof-v1.md']))


def structure(task, body):
    if task['loops'] == 0:
        return True
    if task['loops'] == 1:
        return bool(re.search(r'\bwhile\b', body) and re.search(r'\.pop\s*\(', body))
    # Structural screen, followed by manual inspection of successful candidates.
    matches = list(re.finditer(r'\bwhile\b', body))
    if len(matches) < 2:
        return False
    for m in matches:
        # Loop headers may contain quantified/proof expressions; require a while
        # inside a balanced braced region after an earlier while as a screen.
        for opening in (i for i in range(m.end(), len(body)) if body[i] == '{'):
            depth = 1
            end = opening+1
            while end < len(body) and depth:
                depth += (body[end] == '{') - (body[end] == '}')
                end += 1
            if re.search(r'\bwhile\b', body[opening+1:end-1]):
                return True
    return False


def proposal(text, mode):
    value = json.loads(text)
    keys = {'body', 'ensures'} if mode == 'author' else {'body'}
    if not isinstance(value, dict) or set(value) != keys:
        raise ValueError('unexpected proposal fields')
    body = checked_body(value['body'], 'verus')
    if mode == 'author':
        contract = checked_body(value['ensures'], 'verus')
        if re.search(r'\b(requires|ensures|recommends|decreases|opens_invariants|returns)\b|;', contract):
            raise ValueError('contract must contain only postcondition expressions')
        return body, contract
    return body, None


def schedule():
    return [dict(task=t['id'], repetition=r, mode=mode) for r in range(2)
            for i,t in enumerate(tasks.TASKS)
            for mode in (('supplied','author') if (r+i)%2 == 0 else ('author','supplied'))]


def trial(args, entry):
    task = next(t for t in tasks.TASKS if t['id'] == entry['task'])
    directory = args.out/f"{entry['repetition']}-{task['id']}-{entry['mode']}"
    directory.mkdir()
    started = time.monotonic()
    body, contract, history, attempts = 'values', 'true' if entry['mode']=='author' else task['ensures'], [], []
    feedback = dict(accepted=False, diagnostics='Implement the requested behavior and contract.')
    result = dict(entry, attempts=attempts, success=False)
    try:
        for i in range(3):
            current = dict(task, authored_contract=contract)
            code = tasks.source(current, 'verus', body)
            code = code[:code.index('fn check_contract(')] + '}\n'
            prompt = dict(instruction='Return exactly JSON with body'+(' and ensures fields.' if entry['mode']=='author' else ' field.')+
                ' No tools, declarations, comments, attributes, unsafe or proof bypasses. Preconditions and spec helpers are immutable. '
                'The full checker also checks your declared contract implies the intended behavior. '+
                ('Author ensures as comma-separated Verus postcondition expressions, with result named r.' if entry['mode']=='author' else 'Preserve the supplied contract.'),
                requirement=task['requirement'], source=code,
                syntax='Verus supports ghost bindings, proof blocks, assertions, loop invariants and decreases. Use Vec.set/push/pop; mathematical specification arithmetic differs from machine-width execution.',
                examples=[dict(input=c, output=tasks.oracle(task,c)) for c in tasks.cases(task)[:4]],
                feedback=feedback, history=history, attempt=i+1, maximum_proposals=3)
            text = json.dumps(prompt)
            (directory/f'{i}.prompt.json').write_text(text)
            before = time.monotonic()
            response = generate(args.opencode, MODEL, text, 120, evidence_path=directory/f'{i}.transport.json')
            write(directory/f'{i}.response.json', response)
            record = dict(usage=response['usage'], model_ms=(time.monotonic()-before)*1000,
                          prompt_sha256=sha(text), response_sha256=sha(response['text']))
            attempts.append(record)
            try:
                candidate, authored = proposal(response['text'], entry['mode'])
            except (ValueError, TypeError) as error:
                feedback = dict(accepted=False, diagnostics=str(error))
                record['kind'] = 'proposal-error'
            else:
                body, contract = candidate, authored if authored is not None else contract
                current = dict(task, authored_contract=contract)
                feedback = engine.evaluate(args, current, 'verus', body, tasks.cases(task), directory/f'attempt-{i}')
                record['kind'] = classification(feedback, directory/f'attempt-{i}')
                record['structure'] = structure(task, body)
                if not record['structure']:
                    feedback = dict(feedback, accepted=False, diagnostics=feedback['diagnostics']+' Requested loop/pop structure missing.')
            record['feedback'] = feedback
            history.append(dict(response=response['text'], feedback=feedback))
            if feedback['accepted']:
                break
        current = dict(task, authored_contract=contract)
        hidden = engine.evaluate(args, current, 'verus', body, tasks.cases(task,True), directory/'hidden')
        result.update(status='completed', hidden=hidden, success=hidden['accepted'] and structure(task,body))
    except (RuntimeError, TimeoutError, subprocess.TimeoutExpired) as error:
        result.update(status='blocked', error=str(error))
    captures = [json.loads(p.read_text()) for p in directory.glob('*.transport.json')]
    known = sum_usage([dict(usage=c['known_usage']) for c in captures])
    complete = bool(captures) and all(c['usage_complete'] for c in captures)
    result.update(usage=known if complete else None, known_usage=known, usage_complete=complete,
                  elapsed_ms=(time.monotonic()-started)*1000)
    write(directory/'trial.json',result)
    return result


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--out',type=Path,required=True)
    parser.add_argument('--verus',type=Path,required=True)
    parser.add_argument('--toolchain',type=Path,required=True)
    parser.add_argument('--opencode',default='/home/razze/.opencode/bin/opencode')
    parser.add_argument('--trials',action='store_true')
    parser.add_argument('--resume',action='store_true')
    args=parser.parse_args()
    engine.tasks=tasks
    args.out.mkdir(parents=True,exist_ok=args.resume)
    with (args.out/'.lock').open('a') as lock:
        fcntl.flock(lock,fcntl.LOCK_EX|fcntl.LOCK_NB)
        if not args.resume:
            started=time.monotonic()
            hashes={}
            for name in FILES:
                text=Path(name).read_text();hashes[name]=sha(text)
                dest=args.out/'inputs'/name;dest.parent.mkdir(parents=True,exist_ok=True);dest.write_text(text)
            write(args.out/'manifest.json',dict(sources=hashes,model=MODEL,schedule=schedule(),created_at=time.time()))
            records=[]
            for task in tasks.TASKS:
                for kind,body,contract,expected in [('reference',task['reference'],task['ensures'],True),
                    ('seed','values',task['ensures'],False),('weak-contract',task['reference'],'true',False),
                    ('false-contract',task['reference'],'false',False)]:
                    result=engine.evaluate(args,dict(task,authored_contract=contract),'verus',body,tasks.cases(task,True),args.out/f"{kind}-{task['id']}")
                    if result['accepted'] != expected:
                        raise RuntimeError(f'Preflight failed: {kind} {task["id"]}')
                    records.append(dict(task=task['id'],kind=kind,result=result))
            write(args.out/'preflight.json',dict(records=records,elapsed_seconds=time.monotonic()-started,
                  timing_scope='starts after fixture design; authoring/setup totals unknown'))
        manifest=json.loads((args.out/'manifest.json').read_text())
        assert all(sha(Path(n).read_text())==h for n,h in manifest['sources'].items())
        assert (args.out/'preflight.json').exists()
        if args.trials:
            results=[]
            for entry in schedule():
                directory=args.out/f"{entry['repetition']}-{entry['task']}-{entry['mode']}"
                if directory.exists():
                    raise RuntimeError('Trial exists; refusing replacement request')
                result=trial(args,entry);results.append(result)
                write(args.out/'progress.json',results)
                print(entry,result['status'],result['success'],len(result['attempts']),flush=True)
            write(args.out/'summary.json',dict(trials=results))


if __name__=='__main__':
    main()
