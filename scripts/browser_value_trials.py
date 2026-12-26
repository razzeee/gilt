#!/usr/bin/env python3
"""Prospective browser-maintenance comparison; freeze before any model calls."""
import argparse
import fcntl
import hashlib
import json
import os
from pathlib import Path
import subprocess
import time

from calibration_sandbox import probe
from model_transport import generate, sum_usage
from browser_value_harness import evaluate, write
import browser_value_tasks as tasks

MODEL=dict(providerID='openai',id='gpt-6-astra',variant='medium')
FILES=['scripts/browser_value_trials.py','scripts/browser_value_harness.py','scripts/browser_value_tasks.py',
       'scripts/model_transport.py','scripts/calibration_sandbox.py',
       'benchmarks/browser-agent-value-v1.md','Cargo.toml','Cargo.lock']


def digest(data):return hashlib.sha256(data).hexdigest()


def schedule():
    return [dict(task=t['id'],arm=arm,repetition=r) for r in range(2) for i,t in enumerate(tasks.TASKS)
            for arm in (['typescript','verified'] if (i+r)%2==0 else ['verified','typescript'])]


def prompt(task,arm,body,feedback,history):
    public=tasks.cases(task)
    return dict(instruction='Return exactly JSON with a single string field body containing the replacement function body. Preserve the interface and protected contracts. Inputs are immutable; implement a pure transition without side effects. No tools or external context.',
        requirement=task['requirement'],source=tasks.source(task,arm,body),
        guarantees=task['contracts'],
        language=('Strict TypeScript ES2022. All integer fields/parameters are bigint. Scalar domains are u8=0..255 and u64=0..18446744073709551615; all inputs satisfy their domains. Ordinary local statements are allowed within this function. Return exactly the declared output fields.' if arm=='typescript' else
                  'Verified TypeScript-shaped subset: flat scalar records, u8/u64/boolean, BigInt literals with n suffix, ===/!==, arithmetic, boolean short-circuiting and ternaries. Body must be one return {field: expression, ...}; with exactly the declared fields. No locals, loops, mutation, record calls, casts, spreads, imports or proof escapes. Full function proof checks safe arithmetic and all protected ensures; arithmetic in executable fields cannot wrap.'),
        public_tests=dict(count=len(public),coverage='Boundary cross products: 0/1/2/MAX-1/MAX epochs; current/older/newer tickets; active/inactive and queued/unqueued; retry counts and limits at 0/1/254/255; empty/single/MAX pagination, plus deterministic sampled inputs.',
                          examples=[dict(input=tasks.encode(public[i]),output=tasks.encode(tasks.oracle(task,public[i]))) for i in sorted({0,len(public)-1,*[j*(len(public)-1)//7 for j in range(8)]})]),
        feedback=feedback,history=history,maximum_proposals=3)


def trial(config,entry):
    task=next(t for t in tasks.TASKS if t['id']==entry['task'])
    directory=config.out/f"{entry['repetition']}-{entry['task']}-{entry['arm']}";directory.mkdir()
    baseline=(config.out/'references'/f"{task['id']}.baseline.json").read_text()
    started=time.monotonic();body=tasks.body(task['seed']);history=[];attempts=[]
    feedback=dict(accepted=False,diagnostics='Implement the requested maintenance change. No checker feedback has been generated for your proposal yet.')
    result=dict(entry,attempts=attempts,success=False,status='running')
    try:
        for i in range(3):
            text=json.dumps(prompt(task,entry['arm'],body,feedback,history))
            (directory/f'{i}.prompt.json').write_text(text)
            attempt=dict(prompt_sha256=digest(text.encode()));attempts.append(attempt)
            before=time.monotonic()
            response=generate(config.opencode,MODEL,text,120,evidence_path=directory/f'{i}.transport.json')
            attempt.update(model_ms=(time.monotonic()-before)*1000,usage=response['usage'],response_sha256=digest(response['text'].encode()))
            write(directory/f'{i}.response.json',response)
            try:
                proposed=json.loads(response['text'])
                if not isinstance(proposed,dict) or set(proposed)!={'body'} or not isinstance(proposed['body'],str) or not 0<len(proposed['body'])<=16000:
                    raise ValueError('expected exactly {"body": string}, 1..16000 characters')
            except (ValueError,TypeError) as error:
                feedback=dict(accepted=False,stage='proposal',diagnostics=str(error))
            else:
                body=proposed['body']
                feedback=evaluate(config,task,entry['arm'],body,tasks.cases(task),directory/f'attempt-{i}',baseline)
            attempt['feedback']=feedback
            history.append(dict(response=response['text'],feedback=feedback))
            write(directory/'partial.json',result)
            if feedback['accepted']:break
        hidden=evaluate(config,task,entry['arm'],body,tasks.cases(task,True),directory/'hidden',baseline)
        result.update(status='completed',hidden=hidden,public_accepted=feedback['accepted'],success=feedback['accepted'] and hidden['accepted'])
    except (RuntimeError,TimeoutError,subprocess.TimeoutExpired) as error:
        result.update(status='blocked',error=str(error))
    captures=[json.loads(p.read_text()) for p in directory.glob('*.transport.json')]
    known=sum_usage([dict(usage=c['known_usage']) for c in captures])
    complete=bool(captures) and all(c['usage_complete'] for c in captures) and len(captures)==len(attempts)
    result.update(known_usage=known,usage=known if complete else None,usage_complete=complete,elapsed_ms=(time.monotonic()-started)*1000)
    write(directory/'trial.json',result)
    return result


def prepare(config):
    started=time.monotonic();config.out.mkdir(parents=True,exist_ok=False)
    sources={}
    for name in FILES+[str(p) for p in sorted(Path('src').rglob('*.rs'))]:
        data=Path(name).read_bytes();sources[name]=digest(data)
        dst=config.out/'inputs'/name;dst.parent.mkdir(parents=True,exist_ok=True);dst.write_bytes(data)
    versions={
        'node':subprocess.check_output([str(config.node/'bin/node'),'--version'],text=True).strip(),
        'typescript':json.loads((config.tools/'node_modules/typescript/package.json').read_text())['version'],
        'solver':subprocess.check_output([str(config.tools/'z3'),'-version'],text=True).strip(),
        'compiler_sha256':digest(config.compiler.read_bytes()),
        'node_sha256':digest((config.node/'bin/node').read_bytes()),
        'solver_sha256':digest((config.tools/'z3').read_bytes()),
        'typescript_files':{str(p.relative_to(config.tools)):digest(p.read_bytes()) for p in sorted((config.tools/'node_modules/typescript').rglob('*')) if p.is_file()},
    }
    write(config.out/'manifest.json',dict(sources=sources,versions=versions,model=MODEL,schedule=schedule(),started_at=time.time(),frozen=False,
          config={k:str(getattr(config,k)) for k in ('node','tools','compiler')},unsupported=['merge/deduplicate streamed result collections by stable identity']))
    write(config.out/'sandbox.json',probe(config.node,config.tools))
    refs=config.out/'references';refs.mkdir()
    records=[]
    for task in tasks.TASKS:
        ref=tasks.body(task['expected'])
        src=refs/f"{task['id']}.vts";src.write_text(tasks.source(task,'verified',ref))
        built=subprocess.run([str(config.compiler),'baseline',str(src)],env=dict(os.environ,GILT_Z3=str(config.tools/'z3')),capture_output=True,text=True,timeout=45)
        write(refs/f"{task['id']}.baseline-build.json",dict(exit=built.returncode,stdout=built.stdout,stderr=built.stderr))
        if built.returncode:raise RuntimeError(f'baseline failed: {task["id"]}')
        (refs/f"{task['id']}.baseline.json").write_text(built.stdout)
        write(refs/f"{task['id']}.public.json",tasks.encode(tasks.cases(task)))
        write(refs/f"{task['id']}.hidden.json",tasks.encode(tasks.cases(task,True)))
        for arm in ('typescript','verified'):
            for kind,body,expected in [('reference',ref,True)]+[(k,b,False) for k,b in tasks.mutants(task)]:
                corpus=tasks.cases(task)+(tasks.cases(task,True) if expected else [])
                r=evaluate(config,task,arm,body,corpus,config.out/'preflight'/f"{task['id']}-{arm}-{kind}",built.stdout)
                records.append(dict(task=task['id'],arm=arm,kind=kind,result=r))
                write(config.out/'preflight-progress.json',records)
                if r['accepted']!=expected:raise RuntimeError(f'preflight mismatch: {task["id"]}/{arm}/{kind}')
                if not expected and arm=='typescript' and r['stage']!='behavior':raise RuntimeError('TS defect must be behavioral, not a syntax error')
                if not expected and arm=='verified':
                    build=json.loads((config.out/'preflight'/f"{task['id']}-{arm}-{kind}"/'build.json').read_text())
                    report=json.loads(build['stdout'])
                    if report['status']!='failed' or not any(d.get('counterexample') is not None for d in report['diagnostics']):
                        raise RuntimeError('verified defect must yield a proof counterexample, not just a compiler failure')
    write(config.out/'preflight.json',dict(records=records,elapsed_seconds=time.monotonic()-started))
    manifest=json.loads((config.out/'manifest.json').read_text());manifest.update(frozen=True,frozen_at=time.time())
    manifest['references']={str(p.relative_to(config.out)):digest(p.read_bytes()) for p in sorted(refs.iterdir())}
    write(config.out/'manifest.json',manifest)
    print('Frozen preflight:',len(records),'checks passed',flush=True)


def check_frozen(config):
    manifest=json.loads((config.out/'manifest.json').read_text())
    assert manifest['frozen'] and manifest['model']==MODEL and manifest['schedule']==schedule()
    for name,h in manifest['sources'].items():
        assert digest(Path(name).read_bytes())==h,name
        assert digest((config.out/'inputs'/name).read_bytes())==h,name
    for name,h in manifest['references'].items():assert digest((config.out/name).read_bytes())==h,name
    v=manifest['versions']
    assert digest(config.compiler.read_bytes())==v['compiler_sha256']
    assert digest((config.node/'bin/node').read_bytes())==v['node_sha256']
    assert digest((config.tools/'z3').read_bytes())==v['solver_sha256']
    for name,h in v['typescript_files'].items():assert digest((config.tools/name).read_bytes())==h,name


def main():
    p=argparse.ArgumentParser()
    p.add_argument('--out',type=Path,required=True)
    p.add_argument('--node',type=Path,required=True,help='Node distribution root with bin/node')
    p.add_argument('--tools',type=Path,default=Path('/tmp/opencode/browser-value-tools'))
    p.add_argument('--compiler',type=Path,default=Path('target/debug/gilt-web').resolve())
    p.add_argument('--opencode',default='/home/razze/.opencode/bin/opencode')
    p.add_argument('--prepare',action='store_true')
    p.add_argument('--trials',action='store_true')
    config=p.parse_args()
    if not __debug__:raise RuntimeError('assertions required')
    if config.prepare:prepare(config)
    if config.trials:
        with (config.out/'.lock').open('a') as lock:
            fcntl.flock(lock,fcntl.LOCK_EX|fcntl.LOCK_NB)
            check_frozen(config);results=[]
            for entry in schedule():
                r=trial(config,entry);results.append(r)
                write(config.out/'progress.json',results)
                print(entry,r['status'],r['success'],len(r['attempts']),flush=True)
            write(config.out/'summary.json',dict(trials=results))


if __name__=='__main__':main()
