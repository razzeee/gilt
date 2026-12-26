#!/usr/bin/env python3
"""Reconstruct full ledger traces, model usage and refactor completion evidence."""
import argparse
import hashlib
import json
from pathlib import Path
import re
from ledger_experiment import TASKS, body_of, replace_body, mutated, encode, hidden_traces, sha
from model_transport import sum_usage


def reverse_index_evidence(body):
    """Conservative syntactic evidence; retained source still needs inspection."""
    matches=re.findall(r"let\s+mut\s+(\w+)\s*(?::\s*usize\s*)?=\s*amounts\.len\(\)",body)
    for index in matches:
        name=re.escape(index)
        loop=re.search(r"while\s+"+name+r"\s*(?:>\s*0|!=\s*0)",body)
        decrement=re.search(name+r"\s*(?:-=\s*1|=\s*"+name+r"\s*-\s*1)",body)
        access=re.search(r"amounts\s*\[\s*"+name+r"(?:\s*-\s*1)?\s*\]",body)
        if loop and decrement and access:
            return {"decreasing_index":index,"matched":True}
    return {"matched":False,"requires_manual_inspection":True}


def audit(root):
    summary=json.loads((root/'summary.json').read_text())
    manifest=json.loads((root/'manifest.json').read_text())
    for path,expected in manifest['files'].items():
        file=root/'runner-before-resume.py' if path=='scripts/ledger_experiment.py' and (root/'runner-before-resume.py').exists() else Path(path)
        if path=='scripts/model_transport.py' and (root/'model_transport-original.py').exists():
            file=root/'model_transport-original.py'
        assert hashlib.sha256(file.read_bytes()).hexdigest()==expected,path
    bases={arm:(root/f'reference-{arm}'/'source.rs').read_text() for arm in ('rust','verus')}
    assert {arm:sha(base) for arm,base in bases.items()}==manifest['base_sha256']
    assert json.loads((root/'hidden-traces.json').read_text())==json.loads(json.dumps(hidden_traces()))
    _,expected=encode(hidden_traces())
    assert len(summary['trials'])==16
    seen=set()
    all_sessions=set()
    results=[]
    for trial in summary['trials']:
        key=(trial['task'],trial['arm'],trial['repetition'])
        assert key not in seen
        seen.add(key)
        task=next(t for t in TASKS if t['id']==trial['task'])
        directory=root/f"trial-{trial['repetition']}-{trial['task']}-{trial['arm']}"
        assert json.loads((directory/'trial.json').read_text())==trial
        base=mutated(bases[trial['arm']],task)
        code=base
        measurements=[]
        files=sorted(directory.glob('attempt-*.response.json'),key=lambda p:int(p.name.split('-')[1].split('.')[0]))
        for file in files:
            index=int(file.name.split('-')[1].split('.')[0])
            response=json.loads(file.read_text())
            assert response['model']==summary['model']
            assert response['session_id'] not in all_sessions
            all_sessions.add(response['session_id'])
            measurements.append(response)
            if index<len(trial['attempts']):
                attempt=trial['attempts'][index]
                assert attempt['usage']==response['usage']
                assert attempt['prompt_sha256']==sha((directory/f'attempt-{index}.prompt.json').read_text())
                assert attempt['response_sha256']==sha(response['text'])
            try:
                proposal=json.loads(response['text'])
                if isinstance(proposal,dict) and set(proposal)=={'body'}:
                    code=replace_body(base,task['target'],proposal['body'])
            except (ValueError,TypeError):
                pass
        usage=sum_usage(measurements)
        captured=[json.loads(path.read_text()) for path in directory.glob('attempt-*.transport.json')]
        if captured:
            usage=sum_usage([{'usage': item['known_usage']} for item in captured])
        complete=trial['status']=='completed' and trial.get('usage_complete',True)
        if 'known_usage' in trial:
            assert usage==trial['known_usage']
        if not complete and 'usage_complete' in trial:
            assert trial['usage'] is None
        result={"task":trial['task'],"arm":trial['arm'],"repetition":trial['repetition'],"status":trial['status'],"usage":usage if complete else None,"known_usage":usage,"usage_complete":complete,"all_captured_usage_counted":usage==trial.get('known_usage',trial['usage'])}
        if trial['status']=='completed':
            assert (directory/'hidden'/'source.rs').read_text()==code
            if trial['hidden']['accepted']:
                run=json.loads((directory/'hidden'/'execution.json').read_text())
                assert run['exit']==0
                assert [json.loads(line) for line in run['stdout'].splitlines()]==expected
                # Strict JSON serialization also distinguishes booleans from numbers.
                assert json.dumps([json.loads(line) for line in run['stdout'].splitlines()])==json.dumps(expected)
                if trial['arm']=='verus':
                    build=json.loads((directory/'hidden'/'build.json').read_text())
                    assert build['exit']==0 and re.search(r'verification results:: \d+ verified, 0 errors',build['stdout']+build['stderr'])
            result['behavior_passed']=trial['hidden']['accepted']
            result['changed']=re.sub(r'\s+','',code)!=re.sub(r'\s+','',base)
            if task['id']=='reverse-fold':
                result['reverse_structure']=reverse_index_evidence(body_of(code,'batch_total'))
        results.append(result)
    totals=[]
    for arm in ('rust','verus'):
        selected=[r for r in results if r['arm']==arm]
        known=sum_usage([{'usage':r['known_usage']} for r in selected])
        complete=all(r['usage_complete'] for r in selected)
        totals.append({"arm":arm,"usage":known if complete else None,"known_usage":known,"usage_complete":complete,"behavior_passed":sum(r.get('behavior_passed',False) for r in selected),"structural_refactors_matched":sum(r.get('reverse_structure',{}).get('matched',False) for r in selected)})
    recovered=None
    recovery=root/'recovered-verus-reverse'
    if (recovery/'recovery.json').exists():
        recovered=json.loads((recovery/'recovery.json').read_text())
        messages=json.loads((recovery/'messages.json').read_text())['data']
        prompt=(root/'trial-1-reverse-fold-verus/attempt-0.prompt.json').read_text()
        assert [m['text'] for m in messages if m['type']=='user']==[prompt]
        assert recovered['prompt_sha256']==sha(prompt)
        assistants=[m for m in messages if m['type']=='assistant']
        assert len(assistants)==2 and assistants[0]['finish']=='error'
        assert assistants[0].get('tokens') is None and assistants[1]['finish']=='stop'
        assert recovered['known_usage']==assistants[1]['tokens'] and not recovered['usage_complete']
        proposal=json.loads(''.join(p['text'] for p in assistants[1]['content'] if p['type']=='text'))
        code=replace_body(bases['verus'],'batch_total',proposal['body'])
        assert (recovery/'hidden/source.rs').read_text()==code
        build=json.loads((recovery/'hidden/build.json').read_text())
        run=json.loads((recovery/'hidden/execution.json').read_text())
        assert build['exit']==0 and re.search(r'verification results:: \d+ verified, 0 errors',build['stdout']+build['stderr'])
        assert run['exit']==0 and json.dumps([json.loads(line) for line in run['stdout'].splitlines()])==json.dumps(expected)
        assert reverse_index_evidence(proposal['body'])['matched']
    return {"audit":"passed","unique_model_sessions":len(all_sessions),"snapshots_per_hidden_trace_run":len(expected),"totals":totals,"trials":results,"supplementary_recovery":recovered,"note":"Original totals exclude recovered response; blocked-trial zero is missing usage, not zero consumption. Reverse-index matching is structural evidence, not an independent proof of traversal order."}


if __name__=='__main__':
    parser=argparse.ArgumentParser()
    parser.add_argument('directory',type=Path)
    args=parser.parse_args()
    print(json.dumps(audit(args.directory),indent=2))
