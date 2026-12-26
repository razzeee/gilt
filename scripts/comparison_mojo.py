"""Mojo 1.2 fixtures for the frozen ordered-list tasks."""
from pathlib import Path
from textwrap import indent
from tempfile import TemporaryDirectory

from calibration_sandbox import run


HEADER = """def hits(s: List[UInt64], n: Int, x: UInt64) -> Int:
    var count = 0
    for j in range(n):
        if s[j] == x:
            count += 1
    return count

def decide(a: List[UInt64], b: List[UInt64]) -> List[UInt64]:
"""
DRIVER = '''
from std.ffi import external_call

def read_word() -> UInt64:
    var x = UInt64(0)
    var c = external_call["getchar", Int32]()
    while c >= 48 and c <= 57:
        x = x * 10 + UInt64(c - 48)
        c = external_call["getchar", Int32]()
    return x

def read_list() -> List[UInt64]:
    var out = List[UInt64]()
    for _ in range(Int(read_word())):
        out.append(read_word())
    return out^

def main():
    for _ in range(Int(read_word())):
        var a = read_list()
        var b = read_list()
        print(decide(a, b))
'''
STEPS = {
    'consume': 'if hits(a, i, x) >= hits(b, len(b), x):\n    out.append(x)',
    'retire': 'if hits(a, len(a), x) - hits(a, i, x) > hits(b, len(b), x):\n    out.append(x)',
    'resume': '''if x == 0:
    out = List[UInt64]()
elif hits(out, len(out), x) == 0 and hits(b, len(b), x) == 0:
    out.append(x)''',
    'quota': '''if x != 0 and len(out) < 32 and hits(out, len(out), x) + hits(b, len(b), x) < 2:
    out.append(x)''',
    'reorder': '''for j in range(len(b)):
    if b[j] == x and hits(b, j, x) == hits(a, i, x):
        out.append(UInt64(j))
        break''',
    'batch': '''if x == 0 or hits(a, i, x) != 0 or hits(b, len(b), x) != 1:
    return List[UInt64]()
out.append(b[i])''',
    'replay': '''if hits(b, i, x) == 0:
    for j in range(len(a) // 2 - 1, -1, -1):
        if a[2*j] == x:
            out.append(a[2*j+1])
            break''',
    'rounds': '''if x == 0:
    if valid and start < i:
        out.append(UInt64(number))
    number += 1
    start = i + 1
    valid = True
else:
    valid = valid and hits(a, i, x) == hits(a, start, x) and hits(b, len(b), x) > 0''',
}


def reference(task):
    pre = {'batch':'if len(a) == 0 or len(a) > 32 or len(a) != len(b):\n    return out^\n',
           'rounds':'var valid = True\nvar number = 0\nvar start = 0\n'}.get(task, '')
    axis = 'b' if task == 'replay' else 'a'
    return ('var out = List[UInt64]()\n'+pre+f'for i in range(len({axis})):\n    var x = {axis}[i]\n'
            +indent(STEPS[task], '    ')+'\nreturn out^')


def grade(sdk, body, corpora):
    with TemporaryDirectory() as tmp:
        work = Path(tmp)
        (work/'ld').symlink_to('/usr/bin/ld.bfd')
        (work/'test.mojo').write_text(HEADER+indent(body, '    ')+'\n'+DRIVER)
        def invoke(cmd, stdin=''):
            return run(work, cmd, sdk, sdk, stdin=stdin)
        env = ['env','PATH=/work:/toolchain/bin:/usr/bin','MODULAR_MOJO_MAX_PACKAGE_ROOT=/toolchain','MODULAR_MAX_PACKAGE_ROOT=/toolchain',
               'MODULAR_MOJO_MAX_IMPORT_PATH=/toolchain/lib/mojo']
        built = invoke(env+['/toolchain/bin/mojo','build','test.mojo','-o','program'])
        if built['exit']:
            return {'stage':'build','diagnostic':built['stderr'][-4000:]}
        result = {'stage':'behavior'}
        for label, rows in corpora.items():
            words = [len(rows)]
            for a,b,_ in rows:
                words.extend([len(a),*a,len(b),*b])
            actual = invoke(['./program'], ' '.join(map(str,words))+'\n')
            lines = actual['stdout'].splitlines()
            result[label] = actual['exit']==0 and lines == [str(y) for _,_,y in rows]
            if not result[label]:
                index = next((i for i,(_,_,y) in enumerate(rows) if lines[i:i+1]!=[str(y)]),0)
                result[label+'_error'] = [rows[index],lines[index:index+1],actual['stderr'][-400:]]
        return result
