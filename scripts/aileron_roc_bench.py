"""Paired Aileron decision benchmark. Run from repo root; see frozen protocol."""
import argparse
import hashlib
import itertools
import json
from pathlib import Path
import re
import shutil
import subprocess
import tempfile
import time

from model_transport import generate

ROOT = Path(__file__).resolve().parents[1]
FIX = ROOT/'benchmarks/aileron-roc'
MODEL = dict(providerID='openai', id='gpt-6.2-astra', variant='medium')
PARAMS = 'current: u64, ticket: u64, count: u64, ids_ok: bool, context_ok: bool'
RULES = {
    'remember': 'Return 0 for stale ticket (any ticket unequal to current); else 1 for a count outside 1..=32; else 2 if ids_ok is false; else 3 if context_ok is false; otherwise return 4 to store. Preserve this error precedence.',
    'complete': 'Return 0 for any ticket unequal to current. Otherwise return 1 to clear pending, even when already empty. A completion ignores count, ids_ok and context_ok.',
}
BRANCHES = {'remember': [('ticket != current',0),('count == 0 || count > 32',1),('!ids_ok',2),('!context_ok',3)], 'complete':[('ticket != current',0)]}


def write(p,data):
    p.write_text(json.dumps(data,indent=2)+'\n')


def reference(task,roc=False):
    expr = str(4 if task=='remember' else 1)
    for cond,value in reversed(BRANCHES[task]):
        if roc:
            cond=cond.replace('||','or').replace('!ids_ok','ids_ok == False').replace('!context_ok','context_ok == False')
        expr=f'if {cond} {{ {value} }} else {{ {expr} }}'
    return expr


def source(task,arm,body):
    if arm=='roc':
        return ('app [decide] { pf: platform "./platform.roc" }\n'
                'decide : U64, U64, U64, Bool, Bool -> U64\n'
                'decide = |current, ticket, count, ids_ok, context_ok| {\n'+body+'\n}\n')
    if arm=='verus':
        clauses = ['(ticket != current) ==> r == 0']
        clauses += (['(ticket == current) ==> r == 1'] if task=='complete' else [
            '(ticket == current && !(1 <= count <= 32)) ==> r == 1',
            '(ticket == current && 1 <= count <= 32 && !ids_ok) ==> r == 2',
            '(ticket == current && 1 <= count <= 32 && ids_ok && !context_ok) ==> r == 3',
            '(ticket == current && 1 <= count <= 32 && ids_ok && context_ok) ==> r == 4'])
        return ('use vstd::prelude::*;\nverus! {\n'+f'fn decide({PARAMS}) -> (r: u64)\n'
                +'ensures\n    '+',\n    '.join(clauses)+',\n{\n'+body+'\n}\n}\n')
    return f'fn decide({PARAMS}) -> u64 {{\n'+body+'\n}\n'


HOST = '''fn main() {
    use std::io::BufRead;
    for line in std::io::stdin().lock().lines() {
        let v: Vec<u64> = line.unwrap().split_whitespace().map(|s|s.parse().unwrap()).collect();
        println!("{}", dispatch(v[0], v[1], v[2], v[3]!=0, v[4]!=0));
    }
}
'''
FFI = '''#[link(name="decision", kind="static")]
unsafe extern "C" { fn aileron_decide(current:u64,ticket:u64,count:u64,ids_ok:bool,context_ok:bool)->u64; }
fn dispatch(current:u64,ticket:u64,count:u64,ids_ok:bool,context_ok:bool)->u64 {
    unsafe { aileron_decide(current,ticket,count,ids_ok,context_ok) }
}
'''


def grade(a,task,arm,body):
    # Only confined pure scalar code. No macros, attributes, imports, calls,
    # verifier escapes or declarations outside the supplied function.
    words=set(re.findall(r'[A-Za-z_][A-Za-z_0-9]*',body))
    allowed=set('if else return current ticket count ids_ok context_ok true false True False and or not u64 U64 match _'.split())
    if words-allowed or not re.fullmatch(r'[\w\s<>=!&|;(){}.,+\-]*',body,re.ASCII) or len(body)>4000:
        return dict(ok=False,stage='scope',message=str(sorted(words-allowed)))
    depth=0
    for c in body:
        depth+=(c=='{')-(c=='}')
        if depth<0:break
    if depth:return dict(ok=False,stage='scope',message='unbalanced braces')
    start=time.perf_counter()
    with tempfile.TemporaryDirectory() as temp:
        w=Path(temp);src=source(task,arm,body)
        def cmd(argv,data=None):
            return subprocess.run(argv,cwd=w,input=data,text=True,capture_output=True,timeout=60)
        commands=[]
        if arm=='roc':
            (w/'targets/x64glibc').mkdir(parents=True)
            (w/'platform.roc').write_bytes((FIX/'host-platform.roc').read_bytes())
            (w/'app.roc').write_text(src)
            (w/'host.rs').write_text(FFI+HOST)
            commands=[[a.roc,'build','--target=x64glibc','--output=libdecision.a','app.roc'],[a.rustc,'host.rs','-L','.','-o','host']]
        else:
            (w/'host.rs').write_text(src+'use decide as dispatch;\n'+HOST)
            commands=[[a.verus if arm=='verus' else a.rustc,*(['--compile'] if arm=='verus' else []),'host.rs','-o','host']]
        logs=[]
        for argv in commands:
            r=cmd(argv);logs.append([r.returncode,r.stdout,r.stderr])
            warnings_only = (argv[0]==a.roc and r.returncode==2 and
                             re.search(r'^0 errors and \d+ warnings found .*successfully building:',r.stdout) and
                             (w/'libdecision.a').is_file())
            if (r.returncode and not warnings_only) or (arm=='verus' and not re.search(r'[1-9]\d* verified, 0 errors',r.stdout)):
                return dict(ok=False,stage='build',logs=logs)
        max64=2**64-1
        cases=list(itertools.product([0,1,max64],[0,1,2,max64],[0,1,31,32,33,max64],[0,1],[0,1]))
        expected=[0 if c!=t else (1 if task=='complete' or not 1<=n<=32 else 2 if not i else 3 if not s else 4) for c,t,n,i,s in cases]
        r=cmd(['./host'],''.join(' '.join(map(str,row))+'\n' for row in cases))
        actual=r.stdout.splitlines()
        return dict(ok=r.returncode==0 and actual==list(map(str,expected)),stage='behavior',cases=len(cases),
                    mismatches=sum(x!=str(y) for x,y in zip(actual,expected))+abs(len(actual)-len(expected)),
                    build_and_test_ms=round(1000*(time.perf_counter()-start),1),logs=logs)


def main():
    p=argparse.ArgumentParser()
    for key in ['roc','rustc','verus','out']:p.add_argument('--'+key,type=Path,required=True)
    p.add_argument('--trials',action='store_true')
    a=p.parse_args()
    # Preserve rustup proxy basename if caller supplies rustc from PATH.
    for key in ['roc','rustc','verus','out']:setattr(a,key,getattr(a,key).absolute())
    a.out.mkdir(parents=True,exist_ok=True)
    source_files=[Path(__file__), FIX/'host-platform.roc',FIX/'protocol.md',ROOT/'scripts/model_transport.py']
    hashes={str(f.relative_to(ROOT)):hashlib.sha256(f.read_bytes()).hexdigest() for f in source_files}
    if not a.trials:
        rows=[]
        for task,arm in itertools.product(RULES,['rust','roc','verus']):
            for good in [True,False]:
                b=reference(task,arm=='roc') if good else ('4' if task=='remember' else '1')
                r=grade(a,task,arm,b);rows.append(dict(task=task,arm=arm,reference=good,result=r))
                write(a.out/'preflight.json',rows)
                if good!=r['ok'] or not good and (r['stage']!=('build' if arm=='verus' else 'behavior')):
                    raise RuntimeError(str(rows[-1])[-4000:])
        write(a.out/'freeze.json',dict(sources=hashes,model=MODEL,tools={k:str(getattr(a,k)) for k in ['roc','verus','rustc']}))
        print('12 reference/mutant preflights passed')
        return
    assert json.loads((a.out/'freeze.json').read_text())['sources']==hashes
    rows=[]
    for rep in range(2):
        for j,task in enumerate(RULES):
            arms=['rust','roc','verus'];i=(rep+j)%3
            for arm in arms[i:]+arms[:i]:
                d=a.out/f'{rep}-{task}-{arm}';d.mkdir()
                prompt=('Replace only the scalar return expression inside decide. Return JSON {"body":"..."} only. '
                        'Use if/else expressions or simple comparisons, no local variables, declarations, calls, macros, attributes or proof escapes. '
                        +RULES[task]+'\nScalar ABI: all counters and result unsigned 64-bit, validation flags booleans.\n'
                        +('Roc RC1 uses if cond { x } else { y }, and/or, True/False.\n' if arm=='roc' else '')
                        +source(task,arm,'0'))
                (d/'prompt.txt').write_text(prompt)
                t=time.perf_counter()
                try:
                    resp=generate(shutil.which('opencode'),MODEL,prompt,120,evidence_path=d/'transport.json')
                    elapsed=time.perf_counter()-t;write(d/'response.json',resp)
                    body=json.loads(resp['text'])['body']
                    r=grade(a,task,arm,body)
                    row=dict(rep=rep,task=task,arm=arm,model_s=elapsed,usage=resp['usage'],result=r)
                except (RuntimeError,ValueError,KeyError,TypeError,TimeoutError,subprocess.TimeoutExpired) as e:
                    row=dict(rep=rep,task=task,arm=arm,error=str(e))
                rows.append(row);write(d/'grade.json',row);write(a.out/'results.json',rows)
                print(rep,task,arm,row.get('result',{}).get('ok'),row.get('error',''),flush=True)

if __name__=='__main__':main()
