"""Specialize the proved chain algorithm to the pending kernel, without erasure.

Only the imported module and snapshot-copy adapter change. Verus rechecks every
chain contract against the new kernel's exact model and strengthened invariants.
"""
from pathlib import Path


def specialize(arm):
    if arm not in ('rust', 'verus'):
        raise ValueError('unknown arm')
    suffix = '_rust' if arm == 'rust' else ''
    source = Path(f'examples/verus/chains{suffix}.rs').read_text()
    before = f'#[path = "application{suffix}.rs"]'
    assert source.count(before) == 1
    source = source.replace(before, f'#[path = "pending{suffix}.rs"]')
    start = source.index('pub fn copy_state(')
    end = source.index('pub fn failure_codes(', start)
    adapter = ('pub fn copy_state(s: &State) -> (r: State)\n'
               '    ensures model(r) == model(*s),\n'
               '{ application::copy_state(s) }\n\n' if arm == 'verus' else
               'pub fn copy_state(s: &State) -> State { application::copy_state(s) }\n\n')
    return source[:start] + adapter + source[end:]
