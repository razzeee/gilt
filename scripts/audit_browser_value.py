#!/usr/bin/env python3
"""Reconstruct frozen trial inputs/grades/usage, then recheck final candidates."""
import argparse
import hashlib
import importlib
import json
from pathlib import Path
import statistics
import sys
from types import SimpleNamespace


def load(path):return json.loads(path.read_text())
def digest(data):return hashlib.sha256(data).hexdigest()


def audit(root,recheck,runner_name='browser_value_trials',compiler=None):
    if not __debug__:raise RuntimeError('assertions required')
    manifest=load(root/'manifest.json')
    assert manifest['frozen']
    for name,h in manifest['sources'].items():assert digest((root/'inputs'/name).read_bytes())==h,name
    for name,h in manifest['references'].items():assert digest((root/name).read_bytes())==h,name
    sys.path.insert(0,str(root/'inputs/scripts'))
    runner=importlib.import_module(runner_name)
    tasks=runner.tasks
    import browser_value_harness as harness
    from model_transport import sum_usage
    for module in (tasks,runner,harness):assert Path(module.__file__).resolve().is_relative_to(root/'inputs/scripts')
    assert manifest['schedule']==runner.schedule() and manifest['model']==runner.MODEL

    def grade(directory,task,arm,body,corpus):
        suffix='ts' if arm=='typescript' else 'vts'
        assert (directory/f'candidate.{suffix}').read_text()==tasks.source(task,arm,body)
        built=load(directory/'build.json')
        if built['exit']:
            return False,'compile-or-proof'
        if arm=='verified':
            assert load(directory/'build.json')['stdout']
            report=json.loads(built['stdout']);assert report['status']=='passed'
            assert report['functions'] and all(f['status']=='verified' for f in report['functions'])
        javascript=(directory/'candidate.js').read_text()
        if arm=='verified':
            assert javascript.splitlines()[0]=='// source-sha256: '+digest(tasks.source(task,arm,body).encode())
            baseline=(root/'references'/f"{task['id']}.baseline.json").read_bytes()
            assert javascript.splitlines()[1]=='// baseline-sha256: '+digest(baseline)
        execution=load(directory/'execution.json')
        try:actual=[json.loads(line) for line in execution['stdout'].splitlines()]
        except ValueError:actual=[]
        accepted=execution['exit']==0 and actual==[tasks.encode(tasks.oracle(task,c)) for c in corpus]
        return accepted,'accepted' if accepted else 'behavior'

    preflight=load(root/'preflight.json')['records']
    assert len(preflight)==32
    expected={(t['id'],a,k) for t in tasks.TASKS for a in ['typescript','verified']
              for k in ['reference']+[k for k,_ in tasks.mutants(t)]}
    assert {(r['task'],r['arm'],r['kind']) for r in preflight}==expected
    for r in preflight:
        task=next(t for t in tasks.TASKS if t['id']==r['task']);reference=r['kind']=='reference'
        body=tasks.body(task['expected']) if reference else dict(tasks.mutants(task))[r['kind']]
        accepted,stage=grade(root/'preflight'/f"{r['task']}-{r['arm']}-{r['kind']}",task,r['arm'],body,tasks.cases(task)+(tasks.cases(task,True) if reference else []))
        assert accepted==r['result']['accepted']==reference and stage==r['result']['stage']
    for task in tasks.TASKS:
        for label,hidden in [('public',False),('hidden',True)]:
            assert load(root/'references'/f"{task['id']}.{label}.json")==tasks.encode(tasks.cases(task,hidden))

    summary=load(root/'summary.json')
    assert len(summary['trials'])==16
    rows=[];sessions=set();finals=[]
    for entry,trial in zip(runner.schedule(),summary['trials']):
        assert all(trial[k]==v for k,v in entry.items())
        directory=root/f"{entry['repetition']}-{entry['task']}-{entry['arm']}"
        assert load(directory/'trial.json')==trial
        task=next(t for t in tasks.TASKS if t['id']==entry['task'])
        body=tasks.body(task['seed']);history=[]
        feedback=dict(accepted=False,diagnostics='Implement the requested maintenance change. No checker feedback has been generated for your proposal yet.')
        assert 1<=len(trial['attempts'])<=3
        stages={}
        for i,attempt in enumerate(trial['attempts']):
            text=(directory/f'{i}.prompt.json').read_text()
            assert digest(text.encode())==attempt['prompt_sha256']
            assert json.loads(text)==runner.prompt(task,entry['arm'],body,feedback,history)
            capture=load(directory/f'{i}.transport.json')
            if capture['session_id'] is not None:
                assert capture['session_id'] not in sessions;sessions.add(capture['session_id'])
            response_path=directory/f'{i}.response.json'
            if not response_path.exists():
                assert trial['status']=='blocked' and not capture['usage_complete'] and i==len(trial['attempts'])-1
                stages['transport-failure']=stages.get('transport-failure',0)+1
                continue
            response=load(response_path)
            assert digest(response['text'].encode())==attempt['response_sha256']
            assert response['model']==manifest['model'] and response['session_id']==capture['session_id']
            assert response['message_id']==capture['message_id'] and capture['usage_complete']
            assert response['usage']==capture['known_usage']==attempt['usage']
            if 'feedback' not in attempt:
                assert trial['status']=='blocked' and i==len(trial['attempts'])-1
                stages['evaluation-failure']=stages.get('evaluation-failure',0)+1
                continue
            try:
                proposed=json.loads(response['text'])
                valid=isinstance(proposed,dict) and set(proposed)=={'body'} and isinstance(proposed['body'],str) and 0<len(proposed['body'])<=16000
            except (ValueError,TypeError):valid=False
            if not valid:
                assert attempt['feedback']['stage']=='proposal' and not attempt['feedback']['accepted']
            else:
                body=proposed['body']
                accepted,stage=grade(directory/f'attempt-{i}',task,entry['arm'],body,tasks.cases(task))
                assert accepted==attempt['feedback']['accepted'] and stage==attempt['feedback']['stage']
            feedback=attempt['feedback'];stages[feedback['stage']]=stages.get(feedback['stage'],0)+1
            history.append(dict(response=response['text'],feedback=feedback))
            if feedback['accepted']:assert i==len(trial['attempts'])-1
        if trial['status']=='completed':
            accepted,_=grade(directory/'hidden',task,entry['arm'],body,tasks.cases(task,True))
            assert accepted==trial['hidden']['accepted']
            assert trial['public_accepted']==feedback['accepted']
            assert trial['success']==(feedback['accepted'] and accepted)
            finals.append((directory.name,entry,task,body,accepted))
        else:assert not trial['success']
        captures=[load(p) for p in directory.glob('*.transport.json')]
        known=sum_usage([dict(usage=c['known_usage']) for c in captures])
        complete=bool(captures) and all(c['usage_complete'] for c in captures) and len(captures)==len(trial['attempts'])
        assert trial['known_usage']==known and trial['usage_complete']==complete and trial['usage']==(known if complete else None)
        rows.append(dict(entry,status=trial['status'],success=trial['success'],proposals=len(trial['attempts']),stages=stages,
                         usage_complete=complete,known_usage=known,elapsed_ms=trial['elapsed_ms'],
                         model_ms=sum(a.get('model_ms',0) for a in trial['attempts']),
                         compile_ms=sum(a.get('feedback',{}).get('compile_ms',0) for a in trial['attempts'])))
    if recheck:
        config=SimpleNamespace(**{k:Path(v) for k,v in manifest['config'].items()},out=root)
        if compiler is not None:config.compiler=compiler.resolve()
        versions=manifest['versions']
        assert digest(config.compiler.read_bytes())==versions['compiler_sha256']
        assert digest((config.node/'bin/node').read_bytes())==versions['node_sha256']
        assert digest((config.tools/'z3').read_bytes())==versions['solver_sha256']
        for name,h in versions['typescript_files'].items():assert digest((config.tools/name).read_bytes())==h,name
        for name,entry,task,body,accepted in finals:
            baseline=(root/'references'/f"{task['id']}.baseline.json").read_text()
            checked=harness.evaluate(config,task,entry['arm'],body,tasks.cases(task,True),root/'audit-recheck'/name,baseline)
            assert checked['accepted']==accepted
    rechecked=0
    for name,entry,task,body,accepted in finals:
        directory=root/'audit-recheck'/name
        if directory.exists():
            repeated,_=grade(directory,task,entry['arm'],body,tasks.cases(task,True))
            assert repeated==accepted
            rechecked+=1

    totals={}
    for arm in ['typescript','verified']:
        selected=[r for r in rows if r['arm']==arm]
        totals[arm]=dict(successes=sum(r['success'] for r in selected),proposals=sum(r['proposals'] for r in selected),
                         usage_complete=all(r['usage_complete'] for r in selected),
                         known_usage=sum_usage([dict(usage=r['known_usage']) for r in selected]),
                         median_elapsed_ms=statistics.median(r['elapsed_ms'] for r in selected),
                         model_ms=sum(r['model_ms'] for r in selected),compile_ms=sum(r['compile_ms'] for r in selected))
    ts=totals['typescript'];v=totals['verified']
    def ratio(a,b):return a/b if b else None
    ratios=dict(input=ratio(v['known_usage']['input'],ts['known_usage']['input']),output=ratio(v['known_usage']['output'],ts['known_usage']['output']),
                median_latency=ratio(v['median_elapsed_ms'],ts['median_elapsed_ms']))
    gates=dict(complete_usage=ts['usage_complete'] and v['usage_complete'],
               correctness=v['successes']>=ts['successes'] and min(v['successes'],ts['successes'])>=7,
               input_premium=ratios['input'] is not None and ratios['input']<=1.25,
               output_premium=ratios['output'] is not None and ratios['output']<=1.25,
               latency_premium=ratios['median_latency'] is not None and ratios['median_latency']<=2)
    return dict(audit='passed',rechecked_final_candidates=rechecked,sessions=len(sessions),
                totals=totals,ratios=ratios,gates=gates,mechanical_gate_pass=all(gates.values()),trials=rows,
                note='Manual final-source purity/scope inspection required before interpreting value. No independent authorship or total-cost claim.')


if __name__=='__main__':
    p=argparse.ArgumentParser();p.add_argument('directory',type=Path);p.add_argument('--recheck',action='store_true')
    p.add_argument('--runner',default='browser_value_trials');p.add_argument('--compiler',type=Path);a=p.parse_args()
    root=a.directory.resolve();result=audit(root,a.recheck,a.runner,a.compiler)
    auditor=Path(__file__).read_bytes();result['auditor_sha256']=digest(auditor)
    (root/'auditors').mkdir(exist_ok=True)
    (root/'auditors'/f"{result['auditor_sha256']}.py").write_bytes(auditor)
    (root/'audit.json').write_text(json.dumps(result,indent=2)+'\n')
    print(json.dumps({k:v for k,v in result.items() if k!='trials'},indent=2))
