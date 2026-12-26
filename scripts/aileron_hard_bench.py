"""Freeze controls or run fresh collection proposals. Run from the project root."""
import argparse
from concurrent.futures import ThreadPoolExecutor
import hashlib
import json
from pathlib import Path
import re
import shutil
import tempfile
import time

from aileron_hard_fixtures import roc_reference, rust_reference, source
from aileron_hard_tasks import RULES, cases, oracle
from aileron_roc_bench import MODEL
from calibration_sandbox import run
from model_transport import generate

ROOT = Path(__file__).resolve().parents[1]
ARMS = ('rust', 'roc', 'verus')
DRIVER = '''
fn main() {
    use std::io::BufRead;
    for line in std::io::stdin().lock().lines() {
        let line=line.unwrap();
        let (a,b)=line.split_once('|').unwrap();
        let parse=|s:&str| s.split_whitespace().map(|x| x.parse().unwrap()).collect();
        println!("{:?}",decide(&parse(a),&parse(b)));
    }
}
'''


def write(path, value):
    path.write_text(json.dumps(value, indent=2)+'\n')


def grade(args, task, arm, body):
    if not isinstance(body, str) or re.search(r'\b(unsafe|extern|assume|admit|include|external_body|axiom|std::(fs|env|process)|unreachable_unchecked)\b|#\[', body):
        return {'public': False, 'stage': 'scope'}
    depth = 0
    for char in body:
        depth += (char == '{') - (char == '}')
        if depth < 0:
            break
    if depth:
        return {'public': False, 'stage': 'scope'}
    result = {}
    with tempfile.TemporaryDirectory() as dirname:
        w = Path(dirname)
        def invoke(cmd, stdin=''):
            return run(w, cmd, args.toolchain, args.verus, args.roc, stdin=stdin)
        src = source(task, arm, body)
        if arm != 'roc':
            (w/'main.rs').write_text(src+DRIVER)
            cmd = (['/verus/rust_verify', '--no-cheating', '--compile'] if arm=='verus'
                   else ['/toolchain/bin/rustc', '-C', 'overflow-checks=yes'])
            built = invoke(cmd+['main.rs','-o','app'])
            if built['exit'] and arm=='verus':
                result['verified'] = False
                result['diagnostic'] = built
                built = invoke(cmd+['--no-verify','main.rs','-o','app'])
            if built['exit']:
                return dict(result, public=False, stage='build', build=built)
            if arm=='verus' and 'verified' not in result:
                assert re.search(r'[1-9]\d* verified, 0 errors', built['stdout'])
                result['verified'] = True
        for label in ['public','hidden']:
            rows = cases(task,label=='hidden')
            expected = [oracle(task,*row) for row in rows]
            if arm == 'roc':
                checks = [f'expect decide({a}, {b}) == {want}' for (a,b),want in zip(rows,expected)]
                (w/'Policy.roc').write_text(src+'\n'+'\n'.join(checks)+'\n')
                test = invoke(['/proof-eval','test','--no-cache','Policy.roc'])
                log = test['stdout']+test['stderr']
                passed = re.search(rf'All \({len(rows)}\) tests passed',log)
                if not passed and not (re.search(r'\b[1-9]\d* failed',log) and '0 compiler errors' in log):
                    result[label] = False
                    result[label+'_error'] = test
                    result['stage'] = 'build-or-run'
                    return result
                result[label] = bool(passed and test['exit'] in (0,2))
                if not result[label]:
                    result[label+'_error'] = test
            else:
                stdin = ''.join(' '.join(map(str,a))+'|'+' '.join(map(str,b))+'\n' for a,b in rows)
                test = invoke(['/work/app'],stdin)
                actual = test['stdout'].splitlines()
                result[label] = test['exit']==0 and actual==list(map(str,expected))
                if not result[label]:
                    index = next((i for i,y in enumerate(expected) if i>=len(actual) or actual[i]!=str(y)),0)
                    result[label+'_error'] = dict(input=rows[index],expected=expected[index],actual=actual[index:index+1],stderr=test['stderr'])
        result['stage'] = 'proof' if result.get('verified') is False else 'behavior'
        return result


def accepted(result, hidden=False):
    return result.get('public') and result.get('verified',True) and (not hidden or result.get('hidden'))


def main():
    p=argparse.ArgumentParser()
    for key in ('roc','toolchain','verus','out'):
        p.add_argument('--'+key,type=Path,required=True)
    p.add_argument('--trials',action='store_true')
    args=p.parse_args()
    args.out.mkdir(exist_ok=True,parents=True)
    files=[Path(__file__),*(ROOT/'scripts'/f for f in ['aileron_hard_tasks.py','aileron_hard_fixtures.py','model_transport.py','aileron_roc_bench.py','calibration_sandbox.py']),ROOT/'benchmarks/aileron-hard/protocol.md']
    hashes={f.name:hashlib.sha256(f.read_bytes()).hexdigest() for f in files}
    schedule=[(r,t,ARMS[(i+j+r)%3]) for r in range(2) for i,t in enumerate(RULES) for j in range(3)]
    if not args.trials:
        def preflight(pair):
            task,arm=pair
            ref=roc_reference(task) if arm=='roc' else rust_reference(task,arm=='verus')
            good=grade(args,task,arm,ref)
            bad=grade(args,task,arm,'[]' if arm=='roc' else 'Vec::new()')
            ok=accepted(good,True) and bad.get('public') is False and bad.get('hidden') is False
            write(args.out/f'control-{task}-{arm}.json',dict(good=good,bad=bad))
            print(task,arm,bool(ok),flush=True)
            return ok
        with ThreadPoolExecutor(3) as pool:
            passed=list(pool.map(preflight,[(t,a) for t in RULES for a in ARMS]))
        if not all(passed):
            raise SystemExit('preflight rejected')
        write(args.out/'freeze.json',dict(hashes=hashes,model=MODEL,schedule=schedule))
        return
    assert json.loads((args.out/'freeze.json').read_text())['hashes']==hashes
    def trial(row):
        rep,task,arm=row
        d=args.out/f'{rep}-{task}-{arm}'
        d.mkdir()
        prompt=('Implement the marked function body only. Return JSON {"body":"..."} only. '
                'Inputs a,b are ordered u64 lists of length 0..64. Include any required loop invariants. '
                'Pure body; no I/O, proof escapes or external dependencies. '+RULES[task]+'\n'
                +('Roc RC1: var $i = 0; loops use while $i < a.len() { ... }; '
                  'a.get($i).ok_or(0), list.append(x), and/or. Separate statements with newlines.\n' if arm=='roc' else '')
                +source(task,arm,'/* YOUR BODY */')+'\nPublic examples (a,b,expected):\n'
                +str([(a,b,oracle(task,a,b)) for a,b in cases(task,False)[:6]]))
        for n in (1,2):
            (d/f'prompt-{n}.txt').write_text(prompt)
            start=time.monotonic()
            try:
                response=generate(shutil.which('opencode'),MODEL,prompt,240,d/f'transport-{n}.json')
            except RuntimeError as exc:
                write(d/f'grade-{n}.json',{'stage':'transport','error':str(exc)})
                break
            write(d/f'response-{n}.json',response)
            try:
                result=grade(args,task,arm,json.loads(response['text'])['body'])
            except (ValueError,KeyError,TypeError):
                result={'public':False,'stage':'format'}
            except TimeoutError:
                result={'public':False,'stage':'timeout'}
            write(d/f'grade-{n}.json',dict(result,elapsed=time.monotonic()-start))
            if accepted(result):
                break
            feedback={k:v for k,v in result.items() if 'hidden' not in k}
            prompt+='\nPrevious submission:\n'+response['text']+'\nPublic rejection:\n'+json.dumps(feedback)[:8000]+'\nRepair the body.'
        print(*row,flush=True)
    with ThreadPoolExecutor(4) as pool:
        list(pool.map(trial,schedule))


if __name__=='__main__':
    main()
