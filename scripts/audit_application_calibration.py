#!/usr/bin/env python3
"""Audit the application calibration using its frozen sources and full snapshots."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import statistics
import sys


def digest(text):
    return hashlib.sha256(text.encode()).hexdigest()


def load(path):
    return json.loads(path.read_text())


def preflight_inventory(records, tasks):
    expected = {(arm, 'reference', task['id']) for arm in ('rust', 'verus') for task in tasks}
    expected.update((arm, 'seed', task['id']) for arm in ('rust', 'verus')
                    for task in tasks if task['kind'] == 'repair')
    expected.update((arm, 'composition', None) for arm in ('rust', 'verus'))
    actual = [(row['arm'], row['kind'], row.get('task')) for row in records]
    if len(actual) != len(expected) or set(actual) != expected:
        raise ValueError('missing, duplicated or unexpected preflight evidence')


def require_seed_rejection(directory, arm):
    built = load(directory/'build.json')
    if arm == 'rust':
        if built['exit'] != 0:
            raise ValueError('Rust mutation must compile before behavioral rejection')
    else:
        text = built['stdout'] + built['stderr']
        if not built['exit'] or not re.search(r'verification results:: \d+ verified, [1-9]\d* errors', text):
            raise ValueError('Verus mutation requires recorded proof failure, not a compiler error')


def grade(directory, arm, expected):
    built = load(directory/'build.json')
    if built['exit']:
        return False, False if arm == 'verus' else None
    if arm == 'verus':
        assert re.search(r'verification results:: \d+ verified, 0 errors', built['stdout']+built['stderr'])
    executed = load(directory/'execution.json')
    try:
        actual = [list(map(int, line.split())) for line in executed['stdout'].splitlines()]
    except ValueError:
        actual = []
    return executed['exit'] == 0 and actual == expected, True if arm == 'verus' else None


def sources_match(directory, programs, arm):
    suffix = '_rust' if arm == 'rust' else ''
    assert (directory/'source.rs').read_text() == programs['chain']
    assert (directory/f'pending{suffix}.rs').read_text() == programs['kernel']
    assert (directory/f'accounts{suffix}.rs').read_text() == Path(f'examples/verus/accounts{suffix}.rs').read_text()


def audit(root):
    if not __debug__:
        raise RuntimeError('Audit requires Python assertions; do not use -O or PYTHONOPTIMIZE')
    root = root.resolve()
    manifest = load(root/'manifest.json')
    for name, expected in manifest['files'].items():
        assert digest((root/'inputs'/name).read_text()) == expected, name
    if (root/'audit-support.json').exists():
        for name, expected in load(root/'audit-support.json')['files'].items():
            assert digest((root/'inputs'/name).read_text()) == expected, name
    # Run this audit as a standalone process: imports must resolve to frozen files.
    scripts = root/'inputs/scripts'
    sys.path.insert(0, str(scripts))
    os.chdir(root/'inputs')
    import application_changes as changes
    import application_tasks as tasks
    import pending_kernel as pending
    import model_transport as transport
    for module in (changes, tasks, pending, transport):
        assert Path(module.__file__).resolve().is_relative_to(scripts)
    _, hidden = pending.encode(load(root/'hidden.json'))
    _, public = pending.encode(load(root/'public.json'))
    assert load(root/'hidden.json') == json.loads(json.dumps(pending.corpus()))
    assert load(root/'public.json') == json.loads(json.dumps(tasks.PUBLIC))
    assert manifest['tasks'] == tasks.TASKS
    expected_schedule = [{'task': task['id'], 'arm': arm, 'repetition': repetition}
                         for repetition in range(2) for i, task in enumerate(tasks.TASKS)
                         for arm in (['rust', 'verus'] if (repetition+i) % 2 == 0 else ['verus', 'rust'])]
    assert manifest['schedule'] == expected_schedule
    assert len(manifest['unsupported']) == 8
    preflights = load(root/'preflight.json')
    preflight_inventory(preflights, tasks.TASKS)
    for preflight in preflights:
        arm = preflight['arm']
        base = tasks.bases(arm)
        if preflight['kind'] == 'composition':
            directory = root/f'composition-{arm}'
            chunks = load(root/f'chunks-{arm}.json')
            allowed = [c['target'] for c in chunks]
            programs = changes.merge(base, chunks, allowed, arm)
            assert programs == changes.merge(base, list(reversed(chunks)), allowed, arm)
            required = True
        else:
            task = next(t for t in tasks.TASKS if t['id'] == preflight['task'])
            directory = root/f"{preflight['kind']}-{task['id']}-{arm}"
            programs = (tasks.reference(base, task, arm) if preflight['kind'] == 'reference'
                        else tasks.seed(base, task, arm))
            required = preflight['kind'] == 'reference'
            if required:
                assert changes.structural_check(task['id'], programs, arm)
        sources_match(directory, programs, arm)
        accepted, proof = grade(directory, arm, hidden)
        assert accepted == required == preflight['result']['accepted']
        assert proof == preflight['result']['proof']
        if preflight['kind'] == 'seed':
            require_seed_rejection(directory, arm)
    summary = load(root/'summary.json')
    assert summary['model'] == manifest['model']
    assert summary['unsupported'] == manifest['unsupported']
    assert len(summary['trials']) == 16
    sessions, audited, refactors = set(), [], []
    smoke = load(root/'transport-probe.json')
    assert json.loads(smoke['text']) == {'ready': True} and smoke['model'] == summary['model']
    smoke_metadata = load(root/'transport-probe-metadata.json')
    assert smoke_metadata['session_id'] == smoke['session_id']
    assert smoke_metadata['usage_complete'] and smoke_metadata['known_usage'] == smoke['usage']
    sessions.add(smoke['session_id'])
    for entry, trial in zip(expected_schedule, summary['trials']):
        assert all(trial[key] == value for key, value in entry.items())
        task = next(t for t in tasks.TASKS if t['id'] == entry['task'])
        arm = entry['arm']
        directory = root/f"trial-{entry['repetition']}-{task['id']}-{arm}"
        assert trial == load(directory/'trial.json')
        base = tasks.seed(tasks.bases(arm), task, arm)
        programs = base
        responses = sorted(directory.glob('attempt-*.response.json'),
                           key=lambda p: int(p.name.split('-')[1].split('.')[0]))
        for response_path in responses:
            i = int(response_path.name.split('-')[1].split('.')[0])
            response = load(response_path)
            prompt = (directory/f'attempt-{i}.prompt.json').read_text()
            assert response['model'] == summary['model']
            metadata = load(directory/f'attempt-{i}.transport.json')
            assert metadata['session_id'] == response['session_id']
            assert metadata['usage_complete'] and metadata['known_usage'] == response['usage']
            assert response['session_id'] not in sessions
            sessions.add(response['session_id'])
            prompt_data = json.loads(prompt)
            assert prompt_data['source'] == programs
            assert prompt_data['task'] == task
            assert prompt_data['arm'] == arm
            if i < len(trial['attempts']):
                attempt = trial['attempts'][i]
                assert attempt['prompt_sha256'] == digest(prompt)
                assert attempt['response_sha256'] == digest(response['text'])
                assert attempt['usage'] == response['usage']
            try:
                programs = changes.apply_proposal(programs, json.loads(response['text']), task['allowed'], arm)
            except (ValueError, TypeError):
                assert not (directory/f'attempt-{i}').exists()
            else:
                attempt_dir = directory/f'attempt-{i}'
                if (attempt_dir/'build.json').exists():
                    sources_match(attempt_dir, programs, arm)
                    accepted, proof = grade(attempt_dir, arm, public)
                    if i < len(trial['attempts']) and trial['attempts'][i]['feedback'] is not None:
                        feedback = trial['attempts'][i]['feedback']
                        assert feedback['accepted'] == (accepted and changes.structural_check(task['id'], programs, arm))
                        assert feedback.get('proof') == proof
        captures = [load(path) for path in directory.glob('attempt-*.transport.json')]
        known = transport.sum_usage([{'usage': capture['known_usage']} for capture in captures])
        assert known == trial['known_usage']
        if trial['usage_complete']:
            assert captures and all(c['usage_complete'] for c in captures) and trial['usage'] == known
        else:
            assert trial['usage'] is None
        row = dict(entry, status=trial['status'], proposals_observed=len(responses),
                   usage=trial['usage'], known_usage=known, usage_complete=trial['usage_complete'],
                   elapsed_ms=trial.get('elapsed_ms'), success=False)
        if trial['status'] == 'completed':
            assert len(responses) == len(trial['attempts'])
            sources_match(directory/'hidden', programs, arm)
            accepted, proof = grade(directory/'hidden', arm, hidden)
            structure = changes.structural_check(task['id'], programs, arm)
            changed = programs != base
            assert trial['hidden']['accepted'] == accepted
            assert trial['hidden'].get('proof') == proof
            assert trial['structural'] == structure and trial['changed'] == changed
            success = accepted and structure and (changed or task['kind'] != 'refactor')
            assert trial['success'] == success
            row.update(success=success, behavioral_passed=accepted, structural=structure)
            if task['kind'] == 'refactor':
                refactors.append(dict(entry, structural=structure, source_directory=str(directory/'hidden'),
                                      manual_inspection_required=True))
        audited.append(row)
    totals = []
    assert sorted(total['arm'] for total in summary['totals']) == ['rust', 'verus']
    for total in summary['totals']:
        selected = [r for r in audited if r['arm'] == total['arm']]
        known = transport.sum_usage([{'usage': r['known_usage']} for r in selected])
        assert known == total['known_usage']
        assert sum(r['success'] for r in selected) == total['successes']
        assert all(r['usage_complete'] for r in selected) == total['usage_complete']
        assert total['usage'] == (known if total['usage_complete'] else None)
        assert total['trials'] == len(selected)
        assert total['proposals'] == sum(len(t['attempts']) for t in summary['trials'] if t['arm'] == total['arm'])
        totals.append(dict(total, proposals_observed=sum(r['proposals_observed'] for r in selected)))
    matched_keys = [(task['id'], repetition) for task in tasks.TASKS for repetition in range(2)
                    if all(any(r['task'] == task['id'] and r['repetition'] == repetition and r['arm'] == arm
                               and r['status'] == 'completed' and r['usage_complete'] for r in audited)
                           for arm in ('rust', 'verus'))]
    matched = []
    for arm in ('rust', 'verus'):
        selected = [r for r in audited if r['arm'] == arm and (r['task'], r['repetition']) in matched_keys]
        matched.append({'arm': arm, 'trials': len(selected), 'successes': sum(r['success'] for r in selected),
                        'usage': transport.sum_usage(selected),
                        'proposals': sum(r['proposals_observed'] for r in selected),
                        'median_controller_ms': statistics.median(r['elapsed_ms'] for r in selected) if selected else None})
    return {'audit': 'passed', 'totals': totals, 'matched': matched, 'trials': audited,
            'unique_measured_sessions_including_probe': len(sessions), 'probe_usage': smoke['usage'],
            'hidden_snapshots_per_candidate': len(hidden), 'refactors': refactors,
            'unsupported_cells': 8, 'support': {'rust': '4/4', 'verus': '4/4', 'proof-lang': '0/4'},
            'note': 'Structural candidates require source inspection. Trial costs exclude setup/probe; token components are not billing. This is assistant-authored calibration.'}


if __name__ == '__main__':
    parser = argparse.ArgumentParser()
    parser.add_argument('directory', type=Path)
    parser.add_argument('--write', action='store_true')
    args = parser.parse_args()
    root = args.directory.resolve()
    result = audit(root)
    if args.write:
        (root/'audit.json').write_text(json.dumps(result, indent=2)+'\n')
    print(json.dumps({key: value for key, value in result.items() if key not in ('trials', 'refactors')}, indent=2))
