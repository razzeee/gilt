"""Compare Roc checking/testing and proof-web's protected gate on the same edits."""
import argparse
import json
from pathlib import Path
import subprocess
import tempfile


def run(command, success):
    p = subprocess.run(command, capture_output=True, text=True, timeout=60)
    assert (p.returncode == 0) == success, (command, p.stdout, p.stderr)
    return p.stdout


def main():
    p = argparse.ArgumentParser()
    p.add_argument('--roc', required=True)
    args = p.parse_args()
    root = Path(__file__).resolve().parents[1]
    fixture = root / 'examples/browser-search'
    roc = (root / 'examples/roc-comparison/Search.roc').read_text()
    vts = (fixture / 'transitions.vts').read_text()
    with tempfile.TemporaryDirectory() as tmp:
        temp = Path(tmp)
        for label, r, v in [
            ('reference', 'state.active and ticket == state.epoch', 'state.active && ticket === state.epoch'),
            ('accept-cancelled', 'ticket == state.epoch', 'ticket === state.epoch'),
            ('reject-first-request', 'state.active and ticket == state.epoch and ticket != 1',
             'state.active && ticket === state.epoch && ticket !== 1n'),
        ]:
            rp = temp / 'Search.roc'
            rp.write_text(roc.replace('accepted = state.active and ticket == state.epoch', 'accepted = '+r))
            run([args.roc, 'check', str(rp)], True)
            run([args.roc, 'test', str(rp)], label != 'accept-cancelled')
            vp = temp / 'candidate.vts'
            vp.write_text(vts.replace('accepted: state.active && ticket === state.epoch', 'accepted: '+v))
            js = temp / (label+'.mjs')
            report = json.loads(run([root/'target/debug/gilt-web', 'build', vp,
                                     fixture/'transitions.contracts.json', js], label == 'reference'))
            if label == 'reference':
                run(['node', '--input-type=module', '-e', f"""
                    import assert from 'node:assert/strict';
                    import {{finishSearch}} from '{js.as_uri()}';
                    for(const [epoch,active,ticket,open,accepted] of [
                      [2n,true,2n,false,true],[2n,true,1n,true,false],
                      [2n,false,2n,false,false],[18446744073709551615n,true,0n,true,false]])
                      assert.deepEqual(finishSearch({{epoch,active}},ticket),{{epoch,active:open,accepted}});
                """], True)
            else:
                assert not js.exists()
                assert any(d.get('counterexample') for d in report['diagnostics'])
            if label == 'reject-first-request':
                with rp.open('a') as f:
                    f.write('\nexpect Search.finish({ epoch: 1, active: True }, 1).accepted == True\n')
                run([args.roc,'test',str(rp)], False)
            print(label, 'matched expected outcomes')


if __name__ == '__main__':
    main()
