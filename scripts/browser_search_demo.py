#!/usr/bin/env python3
"""Build a self-contained browser prototype from the protected verified policy."""
import argparse
from pathlib import Path
import re
import shutil
import subprocess


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--out', type=Path, default=Path('target/browser-state'))
    args = parser.parse_args()
    root = Path(__file__).resolve().parents[1]
    out = args.out.resolve()
    out.mkdir(parents=True, exist_ok=False)
    subprocess.run(['cargo', 'build', '--locked', '--bin', 'gilt-web'], cwd=root, check=True)
    example = root / 'examples/browser-search'
    result = subprocess.run([str(root/'target/debug/gilt-web'), 'build',
                             str(example/'transitions.vts'), str(example/'transitions.contracts.json'),
                             str(out/'policy.mjs')], capture_output=True, text=True, check=True)
    (out/'proof.json').write_text(result.stdout)
    for name in ['controller.mjs', 'check.mjs']:
        shutil.copyfile(example/name, out/name)
    checked = subprocess.run(['node', str(out/'check.mjs')], check=True, capture_output=True, text=True)
    (out/'checks.txt').write_text(checked.stdout)
    policy = re.sub(r'^export \{ (\w+) as (\w+) \};$', r'const \2 = \1;', (out/'policy.mjs').read_text(), flags=re.M)
    controller = (out/'controller.mjs').read_text().replace("import {startSearch, cancelSearch, finishSearch} from './policy.mjs';", '').replace('export function ', 'function ')
    html = (example/'prototype.html').read_text().replace("import {createSearch} from './controller.mjs';", policy + '\n' + controller)
    (out/'prototype.html').write_text(html)
    print(checked.stdout.strip())
    print(f'Open {out / "prototype.html"} in a browser. No server required.')


if __name__ == '__main__':
    main()
