#!/usr/bin/env python3
"""Engineering replay of existing TS agent bodies; never a fresh cost trial."""
import argparse
import hashlib
import json
from pathlib import Path
import sys
from types import SimpleNamespace


def main():
    parser=argparse.ArgumentParser()
    parser.add_argument('--pilot',type=Path,default=Path('evidence/browser-agent-value-v2'))
    parser.add_argument('--out',type=Path,required=True)
    parser.add_argument('--compiler',type=Path,default=Path('target/debug/gilt-web'))
    args=parser.parse_args();pilot=args.pilot.resolve();out=args.out.resolve();out.mkdir(parents=True,exist_ok=False)
    manifest=json.loads((pilot/'manifest.json').read_text())
    for name,h in manifest['sources'].items():
        assert hashlib.sha256((pilot/'inputs'/name).read_bytes()).hexdigest()==h
    sys.path.insert(0,str(pilot/'inputs/scripts'))
    import browser_value_tasks as tasks
    from browser_value_harness import evaluate,write
    config=SimpleNamespace(node=Path(manifest['config']['node']),tools=Path(manifest['config']['tools']),compiler=args.compiler.resolve())
    summary=json.loads((pilot/'summary.json').read_text());records=[]
    for trial in summary['trials']:
        if trial['arm']!='typescript' or trial['task'] not in ['drain-refresh','retry-budget']:continue
        assert trial['success']
        task=next(t for t in tasks.TASKS if t['id']==trial['task'])
        name=f"{trial['repetition']}-{trial['task']}-typescript"
        directory=pilot/name;i=len(trial['attempts'])-1
        response=json.loads((directory/f'{i}.response.json').read_text())
        assert hashlib.sha256(response['text'].encode()).hexdigest()==trial['attempts'][i]['response_sha256']
        body=json.loads(response['text'])['body']
        assert (directory/f'attempt-{i}/candidate.ts').read_text()==tasks.source(task,'typescript',body)
        baseline=(pilot/'references'/f"{task['id']}.baseline.json").read_text()
        for label,candidate,expected in [('unchanged',body,True),
            ('unsafe-unused','const unsafe = state.epoch + 1n;\n'+body,False),
            ('wrong-local-condition',body.replace('state.active && ticket === state.epoch','state.active'),False)]:
            result=evaluate(config,task,'verified',candidate,tasks.cases(task)+tasks.cases(task,True),out/f'{name}-{label}',baseline)
            assert result['accepted']==expected,result
            if not expected:
                build=json.loads((out/f'{name}-{label}'/'build.json').read_text());report=json.loads(build['stdout'])
                assert report['status']=='failed' and any(d.get('counterexample') is not None for d in report['diagnostics'])
            records.append(dict(original_trial=name,kind=label,original_response_sha256=trial['attempts'][i]['response_sha256'],body_unchanged=candidate==body,result=result))
    assert len(records)==12
    sources={str(p):hashlib.sha256(p.read_bytes()).hexdigest() for p in [*sorted(Path('src').rglob('*.rs')),Path(__file__),Path('tests/web_bindings.rs')]}
    write(out/'replay.json',dict(status='passed',compiler_sha256=hashlib.sha256(config.compiler.read_bytes()).hexdigest(),sources=sources,records=records,
          note='Four previously measured TS bodies verified unchanged; eight negative controls rejected. Reused engineering evidence, not new agent trials or retroactive pilot gate success.'))
    print('Passed: 4 unchanged TS agent bodies verified; 8 unsafe/incorrect-binding controls rejected with counterexamples.')


if __name__=='__main__':main()
