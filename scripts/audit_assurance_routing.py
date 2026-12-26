#!/usr/bin/env python3
"""Reconstruct the context ablation from frozen sources and retained execution."""
import argparse
import json
import os
from pathlib import Path
import statistics
import sys

from audit_application_calibration import (digest, load, grade, sources_match,
                                            preflight_inventory, require_seed_rejection)


def audit(root, partial=False):
    if not __debug__:
        raise RuntimeError('Assertions required')
    root = root.resolve()
    manifest = load(root/'manifest.json')
    for name, expected in manifest['files'].items():
        assert digest((root/'inputs'/name).read_text()) == expected, name
    sys.path.insert(0, str(root/'inputs/scripts'))
    os.chdir(root/'inputs')
    import assurance_routing as routing
    import application_changes as changes
    import application_tasks as tasks
    import pending_kernel as pending
    import model_transport as transport
    for module in (routing, changes, tasks, pending, transport):
        assert Path(module.__file__).resolve().is_relative_to(root/'inputs/scripts')
    assert manifest['schedule'] == routing.schedule()
    assert manifest['model'] == routing.app.MODEL
    assert load(root/'public.json') == json.loads(json.dumps(routing.PUBLIC))
    assert load(root/'hidden.json') == json.loads(json.dumps(routing.HIDDEN))
    _, public = pending.encode(routing.PUBLIC)
    _, hidden = pending.encode(routing.HIDDEN)
    _, preflight_cases = pending.encode(pending.corpus())
    preflights = load(root/'preflight/preflight.json')
    preflight_inventory(preflights, tasks.TASKS)
    for cell in preflights:
        arm = cell['arm']
        base = tasks.bases(arm)
        if cell['kind'] == 'composition':
            chunks = load(root/f'preflight/chunks-{arm}.json')
            programs = changes.merge(base, chunks, [c['target'] for c in chunks], arm)
            directory = root/f'preflight/composition-{arm}'
            expected = True
        else:
            task = next(t for t in tasks.TASKS if t['id'] == cell['task'])
            expected = cell['kind'] == 'reference'
            programs = tasks.reference(base, task, arm) if expected else tasks.seed(base, task, arm)
            directory = root/f"preflight/{cell['kind']}-{task['id']}-{arm}"
            if expected:
                assert changes.structural_check(task['id'], programs, arm)
            else:
                require_seed_rejection(directory, arm)
        sources_match(directory, programs, arm)
        accepted, proof = grade(directory, arm, preflight_cases)
        assert accepted == expected == cell['result']['accepted']
        assert proof == cell['result']['proof']
    summary = (dict(trials=load(root/'progress.json'), unsupported=manifest['unsupported'])
               if partial else load(root/'summary.json'))
    assert summary['unsupported'] == manifest['unsupported']
    assert len(routing.schedule()) == 16
    if partial:
        assert 0 < len(summary['trials']) <= 16
    else:
        assert len(summary['trials']) == 16
    sessions, rows = set(), []
    for entry, trial in zip(routing.schedule(), summary['trials']):
        assert all(trial[k] == v for k, v in entry.items())
        arm, mode = entry['condition'].split('-')
        task = next(t for t in tasks.TASKS if t['id'] == entry['task'])
        directory = root/entry['condition']/f"trial-{entry['repetition']}-{entry['task']}-{arm}"
        assert trial == dict(load(directory/'trial.json'), condition=entry['condition'])
        base = tasks.seed(tasks.bases(arm), task, arm)
        programs = base
        sources_match(directory/'initial', base, arm)
        initial_accepted, initial_proof = grade(directory/'initial', arm, public)
        responses = sorted(directory.glob('attempt-*.response.json'))
        history, prompt_bytes = [], 0
        for i, response_path in enumerate(responses):
            assert response_path.name == f'attempt-{i}.response.json'
            response = load(response_path)
            prompt = (directory/f'attempt-{i}.prompt.json').read_text()
            payload = json.loads(prompt)
            assert prompt == routing.prompt_for(task, arm, programs, payload['feedback'], history, i, mode)
            if i:
                assert payload['feedback'] == trial['attempts'][i-1]['feedback']
            else:
                assert payload['feedback']['accepted'] == initial_accepted
                assert payload['feedback'].get('proof') == initial_proof
            prompt_bytes += len(prompt.encode())
            assert response['model'] == manifest['model']
            assert response['session_id'] not in sessions
            sessions.add(response['session_id'])
            capture = load(directory/f'attempt-{i}.transport.json')
            assert capture['session_id'] == response['session_id']
            assert capture['usage_complete'] and capture['known_usage'] == response['usage']
            if i >= len(trial['attempts']):
                assert trial['status'] != 'completed'
                continue
            attempt = trial['attempts'][i]
            assert attempt['prompt_sha256'] == digest(prompt)
            assert attempt['response_sha256'] == digest(response['text'])
            assert attempt['usage'] == response['usage']
            feedback = attempt['feedback']
            try:
                programs = changes.apply_proposal(programs, json.loads(response['text']), task['allowed'], arm)
            except (TypeError, ValueError):
                assert not feedback['accepted']
            else:
                sources_match(directory/f'attempt-{i}', programs, arm)
                accepted, proof = grade(directory/f'attempt-{i}', arm, public)
                assert feedback['accepted'] == (accepted and changes.structural_check(task['id'], programs, arm))
                assert feedback.get('proof') == proof
            history.append(dict(response=response['text'], feedback=feedback))
        captures = [load(p) for p in directory.glob('attempt-*.transport.json')]
        known = transport.sum_usage([dict(usage=c['known_usage']) for c in captures])
        assert known == trial['known_usage']
        if trial['usage_complete']:
            assert captures and all(c['usage_complete'] for c in captures) and trial['usage'] == known
        else:
            assert trial['usage'] is None
        if trial['status'] == 'completed':
            assert len(responses) == len(trial['attempts'])
            sources_match(directory/'hidden', programs, arm)
            accepted, proof = grade(directory/'hidden', arm, hidden)
            assert accepted == trial['hidden']['accepted'] and proof == trial['hidden']['proof']
            structure = changes.structural_check(task['id'], programs, arm)
            assert trial['success'] == (accepted and structure and (programs != base or task['kind'] != 'refactor'))
        rows.append(dict(entry, status=trial['status'], success=trial.get('success', False),
                         usage_complete=trial['usage_complete'], usage=trial['usage'], known_usage=known,
                         proposals=len(responses), elapsed_ms=trial.get('elapsed_ms'), prompt_bytes=prompt_bytes,
                         model_ms=sum(a.get('model_ms') or 0 for a in trial['attempts']),
                         proposal_compile_ms=sum((a.get('feedback') or {}).get('compile_ms', 0) for a in trial['attempts']),
                         proposal_execution_ms=sum((a.get('feedback') or {}).get('execution_ms', 0) for a in trial['attempts'])))
    totals = {}
    complete = len(rows) == 16 and all(r['status'] == 'completed' and r['usage_complete'] for r in rows)
    for condition in routing.CONDITIONS:
        selected = [r for r in rows if r['condition'] == condition]
        totals[condition] = dict(successes=sum(r['success'] for r in selected),
            proposals=sum(r['proposals'] for r in selected),
            usage=transport.sum_usage(selected) if all(r['usage_complete'] for r in selected) else None,
            median_ms=statistics.median(r['elapsed_ms'] for r in selected) if complete else None,
            prompt_bytes=sum(r['prompt_bytes'] for r in selected),
            model_ms=sum(r['model_ms'] for r in selected),
            proposal_compile_ms=sum(r['proposal_compile_ms'] for r in selected),
            proposal_execution_ms=sum(r['proposal_execution_ms'] for r in selected))
    gates = {}
    if complete:
        v, full, r = (totals[k] for k in ('verus-interface', 'verus-full', 'rust-interface'))
        gates = dict(verified_success=v['successes'] == 4,
            input_saving=v['usage']['input'] <= .8*full['usage']['input'],
            output_nonincrease=v['usage']['output'] <= full['usage']['output'],
            latency_nonregression=v['median_ms'] <= 1.1*full['median_ms'],
            parity_input=v['usage']['input'] <= 1.1*r['usage']['input'],
            parity_output=v['usage']['output'] <= 1.1*r['usage']['output'],
            parity_latency=v['median_ms'] <= 1.1*r['median_ms'],
            parity_behavior=v['successes'] >= r['successes'])
    groups = {task: {c: sum(r['known_usage']['input'] for r in rows if r['task'] == task and r['condition'] == c)
                    for c in routing.CONDITIONS} for task in routing.TASK_IDS}
    return dict(audit='passed', partial=partial, complete=complete, totals=totals, gates=gates, task_group_inputs=groups,
                sessions=len(sessions), trials=rows, unsupported=manifest['unsupported'],
                all_first_proposal=all(r['success'] and r['proposals'] == 1 for r in rows),
                public_snapshots=len(public), hidden_snapshots=len(hidden),
                note='Context ablation, not proof synthesis. Two reused assistant-authored tasks; no population confidence claim.')


if __name__ == '__main__':
    parser = argparse.ArgumentParser()
    parser.add_argument('directory', type=Path)
    parser.add_argument('--write', action='store_true')
    parser.add_argument('--partial', action='store_true', help='Audit retained completed prefix; never a final decision')
    args = parser.parse_args()
    root = args.directory.resolve()
    result = audit(root, partial=args.partial)
    if args.write:
        (root/('partial-audit.json' if args.partial else 'audit.json')).write_text(json.dumps(result, indent=2)+'\n')
    print(json.dumps({k: v for k, v in result.items() if k != 'trials'}, indent=2))
