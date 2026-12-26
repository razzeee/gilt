#!/usr/bin/env python3
"""Audit protected versus authored contracts against frozen intended guarantees."""
import argparse
import json
from pathlib import Path
import re
import statistics
import sys

from application_changes import sha


def load(path):
    return json.loads(path.read_text())


def audit(root):
    if not __debug__:
        raise RuntimeError('Assertions required')
    manifest=load(root/'manifest.json')
    for name,expected in manifest['sources'].items():
        assert sha((root/'inputs'/name).read_text())==expected
    # The helper imported above only hashes text; load task/runner modules frozen.
    for name in ('application_changes','calibration','calibration_tasks','model_transport'):
        sys.modules.pop(name,None)
    sys.path.insert(0,str(root/'inputs/scripts'))
    import broad_proof_tasks as tasks
    import broad_proof_trials as runner
    from model_transport import sum_usage
    for module in (tasks,runner):
        assert Path(module.__file__).resolve().is_relative_to(root/'inputs/scripts')

    def grade(directory,task,body,contract,hidden=False):
        assert (directory/'candidate.rs').read_text()==tasks.source(dict(task,authored_contract=contract),'verus',body)
        build=load(directory/'build.json'); text=build['stdout']+build['stderr']
        if build['exit']:
            return False, 'proof-failure' if re.search(r'verification results:: \d+ verified, [1-9]\d* errors',text) else 'compiler-or-infrastructure-failure'
        assert re.search(r'verification results:: \d+ verified, 0 errors',text)
        execution=load(directory/'execution.json')
        actual=[json.loads(line) for line in execution['stdout'].splitlines()]
        accepted=execution['exit']==0 and actual==[tasks.oracle(task,c) for c in tasks.cases(task,hidden)]
        return accepted,'accepted' if accepted else 'behavior-failure'

    preflight=load(root/'preflight.json')['records']
    expected={(t['id'],k) for t in tasks.TASKS for k in ('reference','seed','weak-contract','false-contract')}
    assert len(preflight)==12 and {(r['task'],r['kind']) for r in preflight}==expected
    for record in preflight:
        task=next(t for t in tasks.TASKS if t['id']==record['task']); kind=record['kind']
        body='values' if kind=='seed' else task['reference']
        contract={'weak-contract':'true','false-contract':'false'}.get(kind,task['ensures'])
        accepted,failure=grade(root/f"{kind}-{task['id']}",task,body,contract,True)
        assert accepted==record['result']['accepted']==(kind=='reference')
        if not accepted:
            assert failure=='proof-failure', 'invalid preflight must be proof rejection, not compilation failure'
    summary=load(root/'summary.json')
    assert manifest['schedule']==runner.schedule() and manifest['model']==runner.MODEL
    assert len(summary['trials'])==12
    sessions, rows=set(),[]
    for entry,trial in zip(runner.schedule(),summary['trials']):
        assert all(trial[k]==v for k,v in entry.items())
        task=next(t for t in tasks.TASKS if t['id']==entry['task'])
        directory=root/f"{entry['repetition']}-{task['id']}-{entry['mode']}"
        assert load(directory/'trial.json')==trial
        body='values';contract='true' if entry['mode']=='author' else task['ensures'];history=[]
        kinds={}
        for i,attempt in enumerate(trial['attempts']):
            text=(directory/f'{i}.prompt.json').read_text(); prompt=json.loads(text)
            response=load(directory/f'{i}.response.json');capture=load(directory/f'{i}.transport.json')
            assert sha(text)==attempt['prompt_sha256'] and sha(response['text'])==attempt['response_sha256']
            code=tasks.source(dict(task,authored_contract=contract),'verus',body)
            assert prompt['source']==code[:code.index('fn check_contract(')]+'}\n'
            assert prompt['requirement']==task['requirement'] and prompt['history']==history
            assert prompt['examples']==[dict(input=c,output=tasks.oracle(task,c)) for c in tasks.cases(task)[:4]]
            if i:
                assert prompt['feedback']==trial['attempts'][i-1]['feedback']
            else:
                assert prompt['feedback']==dict(accepted=False,diagnostics='Implement the requested behavior and contract.')
            assert response['model']==manifest['model'] and response['session_id'] not in sessions
            sessions.add(response['session_id'])
            assert capture['session_id']==response['session_id']
            assert capture['usage_complete'] and capture['known_usage']==response['usage']==attempt['usage']
            try:
                candidate,authored=runner.proposal(response['text'],entry['mode'])
            except (TypeError,ValueError):
                assert attempt['kind']=='proposal-error' and not attempt['feedback']['accepted']
            else:
                body,contract=candidate,authored if authored is not None else contract
                accepted,kind=grade(directory/f'attempt-{i}',task,body,contract)
                assert attempt['kind']==kind
                assert attempt['structure']==runner.structure(task,body)
                assert attempt['feedback']['accepted']==(accepted and attempt['structure'])
            kinds[attempt['kind']]=kinds.get(attempt['kind'],0)+1
            history.append(dict(response=response['text'],feedback=attempt['feedback']))
        if trial['status']=='completed':
            accepted,_=grade(directory/'hidden',task,body,contract,True)
            assert trial['success']==(accepted and runner.structure(task,body))
        captures=[load(p) for p in directory.glob('*.transport.json')]
        known=sum_usage([dict(usage=c['known_usage']) for c in captures])
        complete=bool(captures) and all(c['usage_complete'] for c in captures)
        assert known==trial['known_usage'] and complete==trial['usage_complete']
        assert trial['usage']==(known if complete else None)
        rows.append(dict(entry,status=trial['status'],success=trial['success'],usage_complete=complete,
                         usage=trial['usage'],known_usage=known,proposals=len(trial['attempts']),
                         elapsed_ms=trial['elapsed_ms'],kinds=kinds))
    totals={}
    for mode in ('supplied','author'):
        selected=[r for r in rows if r['mode']==mode]
        kinds={}
        for row in selected:
            for kind,n in row['kinds'].items():kinds[kind]=kinds.get(kind,0)+n
        totals[mode]=dict(successes=sum(r['success'] for r in selected),
             proposals=sum(r['proposals'] for r in selected),kinds=kinds,
             known_usage=sum_usage([dict(usage=r['known_usage']) for r in selected]),
             usage_complete=all(r['usage_complete'] for r in selected),
             median_ms=statistics.median(r['elapsed_ms'] for r in selected))
    return dict(audit='passed',all_completed=all(r['status']=='completed' for r in rows),
                totals=totals,trials=rows,sessions=len(sessions),
                note='Discovery pilot; authored contracts checked against protected target. Manual structure inspection still required.')


if __name__=='__main__':
    parser=argparse.ArgumentParser();parser.add_argument('directory',type=Path);args=parser.parse_args()
    root=args.directory.resolve();result=audit(root)
    (root/'audit.json').write_text(json.dumps(result,indent=2)+'\n')
    print(json.dumps({k:v for k,v in result.items() if k!='trials'},indent=2))
