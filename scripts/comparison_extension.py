"""Extend the frozen collection benchmark without changing its original grader."""
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
import argparse
import hashlib
import json
import re
import shutil
import tempfile

import comparison_mojo as mojo
import comparison_trace as trace
from aileron_hard_bench import DRIVER, MODEL, write
from aileron_hard_fixtures import source
from aileron_hard_tasks import RULES, cases, oracle
from calibration_sandbox import run
from model_transport import generate

ROOT = Path(__file__).resolve().parents[1]
OUT = ROOT/'evidence/aileron-valen-mojo'
SDK = next((ROOT/'target/mojo-comparison/lib').glob('python*/site-packages/modular'))
RUST = next(Path.home().glob('.rustup/toolchains/1.98.1-*'))
VERUS = ROOT/'target/aileron-tools/verus-x86-linux'
ROC = next((ROOT/'target/comparison-roc').glob('*/roc'))


def corpus(task):
    if task=='trace':
        return {k:trace.corpus(k=='hidden') for k in ('public','hidden')}
    return {k:[(a,b,oracle(task,a,b)) for a,b in cases(task,k=='hidden')] for k in ('public','hidden')}


def fixture(arm,body):
    if arm=='mojo':
        return mojo.HEADER+'\n'+body
    if arm=='verus':
        return ('use vstd::prelude::*;\nverus! {\n'+trace.SPEC+
                'fn decide(a:&Vec<u64>, b:&Vec<u64>)->(out:Vec<u64>)\n'
                'requires a.len()==b.len(), a.len()<=64,\n'
                'ensures out@==model(a@,b@,a.len() as int)\n{\n'+body+'\n}\n}\n')
    return source('consume',arm,body)


def grade(task,arm,body):
    if not isinstance(body,str) or len(body)>24000 or re.search(
        r'\b(unsafe|extern|assume|admit|external_body|axiom|import|external_call|read_word|read_list|print|include)\b|#\[',body):
        return {'stage':'scope'}
    rows=corpus(task)
    if arm=='mojo':
        return mojo.grade(SDK,body,rows)
    depth=0
    for c in body:
        depth+=(c=='{')-(c=='}')
        if depth<0: break
    if depth: return {'stage':'scope'}
    with tempfile.TemporaryDirectory() as tmp:
        w=Path(tmp)
        def invoke(cmd,stdin=''):
            return run(w,cmd,RUST,VERUS,ROC,stdin)
        src=fixture(arm,body)
        result={'stage':'behavior'}
        if arm!='roc':
            (w/'main.rs').write_text(src+DRIVER)
            cmd=['/verus/rust_verify','--no-cheating','--compile'] if arm=='verus' else ['/toolchain/bin/rustc','-C','overflow-checks=yes']
            built=invoke(cmd+['main.rs','-o','program'])
            if arm=='verus':
                result['verified']=not built['exit'] and ' verified, 0 errors' in built['stdout']
                if not result['verified']:
                    result['diagnostic']=built['stderr'][-4000:]
                    built=invoke(cmd+['--no-verify','main.rs','-o','program'])
            if built['exit']:
                return dict(result,stage='build',diagnostic=built['stderr'][-4000:])
        for label,examples in rows.items():
            if arm=='roc':
                (w/'Policy.roc').write_text(src+'\n'+'\n'.join(f'expect decide({a},{b}) == {y}' for a,b,y in examples))
                log=invoke(['/proof-eval','test','--no-cache','Policy.roc'])
                text=log['stdout']+log['stderr']
                result[label]=f'All ({len(examples)}) tests passed' in text and log['exit'] in (0,2)
                if not result[label]:
                    result[label+'_error']=text[:3000]
                    if '0 compiler errors' not in text: result['stage']='build'
            else:
                data=''.join(' '.join(map(str,a))+'|'+' '.join(map(str,b))+'\n' for a,b,_ in examples)
                log=invoke(['./program'],data)
                lines=log['stdout'].splitlines()
                result[label]=not log['exit'] and lines==[str(y) for _,_,y in examples]
                if not result[label]:
                    index=next((i for i,(_,_,y) in enumerate(examples) if lines[i:i+1]!=[str(y)]),0)
                    result[label+'_error']=[examples[index],lines[index:index+1],log['stderr'][:400]]
        return result


def good(g,hidden=True):
    return bool(g.get('public') and g.get('verified',True) and (not hidden or g.get('hidden')))


def controls(pair):
    t,a=pair
    ref=trace.reference(a) if t=='trace' else mojo.reference(t)
    mutant={'mojo':'return List[UInt64]()','roc':'[]'}.get(a,'Vec::new()')
    pos,neg=grade(t,a,ref),grade(t,a,mutant)
    write(OUT/f'controls-{t}-{a}.json',{'reference':pos,'empty':neg})
    ok=good(pos) and neg.get('public') is False and neg.get('hidden') is False
    print(t,a,'preflight',ok,flush=True)
    return ok


def trial(row):
    r,t,a=row
    d=OUT/f'{r}-{t}-{a}'
    d.mkdir()
    rule=trace.RULE if t=='trace' else RULES[t]
    examples=corpus(t)['public'][:6]
    prompt=('Implement the marked function body only. Return JSON {"body":"..."} only. '
            'Inputs a,b are ordered u64 lists of length 0..64. Include any required loop invariants. '
            'Pure body; no I/O, proof escapes or external dependencies. '+rule+'\n'+
            ('Mojo 1.2.0: var out = List[UInt64](); out.append(x); return out^. Separate statements with newlines.\n' if a=='mojo' else
             'Roc RC1: var $i = 0; a.get($i).ok_or(0); while, and/or. Separate statements with newlines.\n' if a=='roc' else '')+
            fixture(a,'BODY')+'\nPublic examples (a,b,expected):\n'+str(examples))
    for i in (1,2):
        (d/f'prompt-{i}.txt').write_text(prompt)
        try:
            resp=generate(shutil.which('opencode'),MODEL,prompt,240,d/f'transport-{i}.json')
        except RuntimeError as err:
            write(d/f'grade-{i}.json',{'stage':'transport','diagnostic':str(err)})
            break
        write(d/f'response-{i}.json',resp)
        try:
            g=grade(t,a,json.loads(resp['text'])['body'])
        except (ValueError,TypeError,KeyError):
            g={'stage':'format'}
        except TimeoutError:
            g={'stage':'timeout'}
        write(d/f'grade-{i}.json',g)
        if good(g,False): break
        prompt+='\nPrevious submission:\n'+resp['text']+'\nPublic rejection:\n'+json.dumps({k:v for k,v in g.items() if not k.startswith('hidden')})[:8000]+'\nRepair once.'
    print(*row,flush=True)


def main():
    p=argparse.ArgumentParser()
    p.add_argument('--trials',action='store_true')
    args=p.parse_args()
    OUT.mkdir(exist_ok=True)
    pairs=[(t,'mojo') for t in RULES]+[('trace',a) for a in ('rust','roc','verus','mojo')]
    schedule=[(r,*pair) for r in range(2) for pair in pairs]
    files=[Path(__file__),Path(mojo.__file__),Path(trace.__file__),ROOT/'scripts/aileron_hard_tasks.py',ROOT/'scripts/model_transport.py']
    manifest={'schedule':schedule,'model':MODEL,'hashes':{f.name:hashlib.sha256(f.read_bytes()).hexdigest() for f in files}}
    with ThreadPoolExecutor(3) as pool:
        if not args.trials:
            assert all(list(pool.map(controls,pairs)))
            write(OUT/'freeze.json',manifest)
        else:
            assert json.loads((OUT/'freeze.json').read_text())==json.loads(json.dumps(manifest))
            list(pool.map(trial,schedule))


if __name__=='__main__': main()
