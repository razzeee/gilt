"""New vector transformation fixtures; references are host-only."""
import random

MAX = (1 << 64)-1
TASKS = [
    dict(id='clear-suffix', params='values: Vec<u64>, start: usize', args='values, start',
         requirement='Consume a vector and clear every element at or after start to zero. Preserve the prefix and length. start may equal the length. Use an iterative while loop.',
         requires='start <= values.len()', expected='if j >= start { 0 } else { values@[j] }',
         initial='start', limit='out.len()', update='0',
         processed='if j >= start && j < i { 0 } else { original[j] }',
         bounds='start <= i <= out.len()'),
    dict(id='raise-floor', params='values: Vec<u64>, floor: u64', args='values, floor',
         requirement='Consume a vector and replace each element smaller than floor with floor; preserve larger elements and length. Handle full u64 values without arithmetic overflow. Use an iterative while loop.',
         requires='true', expected='if values@[j] < floor { floor } else { values@[j] }',
         initial='0', limit='out.len()', update='if out[i] < floor { floor } else { out[i] }',
         processed='if j < i && original[j] < floor { floor } else { original[j] }',
         bounds='i <= out.len()'),
    dict(id='clear-window', params='values: Vec<u64>, start: usize, end: usize', args='values, start, end',
         requirement='Consume a vector and clear exactly the half-open interval [start,end) to zero. Preserve all other elements and length. Empty intervals are allowed. Use an iterative while loop.',
         requires='start <= end <= values.len()', expected='if start <= j && j < end { 0 } else { values@[j] }',
         initial='start', limit='end', update='0',
         processed='if start <= j && j < i { 0 } else { original[j] }',
         bounds='start <= i <= end <= out.len()'),
]


def reference(task, arm, frame=True):
    body = vector_reference(task, arm, frame)
    return (body.replace('values@', 'model(values)').replace('out.len()', 'out.values.len()')
            .replace('out@[', 'out.values@[').replace('out[', 'out.values[').replace('out.set(', 'out.values.set(')
            .replace('original.len()', 'original.items.len()').replace('original[', 'original.items[')
            .replace('out.values.len() == original.items.len(),',
                     'out.values.len() == original.items.len(),\n            out.generation == original.generation,'))


def vector_reference(task, arm, frame=True):
    if arm == 'rust':
        return f"let mut out = values; let mut i = {task['initial']}; while i < {task['limit']} {{ out[i] = {task['update']}; i += 1; }} out"
    fact = 'original == values@,' if frame else ''
    return f'''let ghost original = values@;
    let mut out = values;
    let mut i: usize = {task['initial']};
    while i < {task['limit']}
        invariant
            {fact}
            {task['bounds']},
            out.len() == original.len(),
            forall|j: int| 0 <= j < out.len() ==> out@[j] == ({task['processed']}),
        decreases {task['limit']} - i,
    {{
        let value = {task['update']};
        out.set(i, value);
        i += 1;
    }}
    out'''


def source(task, arm, body):
    params = task['params'].replace('values: Vec<u64>', 'values: State')
    requires = task['requires'].replace('values.len()', 'values.values.len()')
    expected = task['expected'].replace('values@[', 'model(values).items[')
    if arm == 'rust':
        return f"struct State {{ values: Vec<u64>, generation: u64 }}\nfn candidate({params}) -> State {{\n{body}\n}}\n"
    return f'''use vstd::prelude::*;
verus! {{
struct State {{ values: Vec<u64>, generation: u64 }}
struct Model {{ items: Seq<u64>, generation: u64 }}
spec fn model(s: State) -> Model {{ Model {{ items: s.values@, generation: s.generation }} }}
fn candidate({params}) -> (r: State)
    requires {requires},
    ensures model(r).items.len() == model(values).items.len(),
        model(r).generation == model(values).generation,
        forall|j: int| 0 <= j < model(r).items.len() ==> model(r).items[j] == ({expected}),
{{
{body}
}}
}}
'''


def driver(task):
    extra = 'let start: usize = p.next().unwrap().parse().unwrap();'
    if task['id'] == 'raise-floor':
        extra = 'let floor: u64 = p.next().unwrap().parse().unwrap();'
    if task['id'] == 'clear-window':
        extra += 'let end: usize = p.next().unwrap().parse().unwrap();'
    return '''fn main() { use std::io::BufRead;
for line in std::io::stdin().lock().lines() { let line=line.unwrap(); let mut p=line.split_whitespace();
let n: usize=p.next().unwrap().parse().unwrap();
let values: Vec<u64>=(0..n).map(|_|p.next().unwrap().parse().unwrap()).collect();
let generation: u64=p.next().unwrap().parse().unwrap();
''' + extra + f'let r = candidate({task["args"].replace("values", "State { values, generation }")}); println!("[{{}},{{:?}}]", r.generation, r.values);' + '}}\n'


def cases(task, hidden=False):
    rng = random.Random(20261020 + TASKS.index(task) + (100 if hidden else 0))
    result = []
    for k in range(512 if hidden else 64):
        n = rng.randrange(0, 33)
        values = [rng.choice([0, 1, MAX, rng.randrange(MAX+1)]) for _ in range(n)]
        if task['id'] == 'raise-floor':
            args = [rng.choice([0, 1, MAX, rng.randrange(MAX+1)])]
        else:
            start = rng.randrange(n+1)
            args = [start] + ([rng.randrange(start, n+1)] if task['id'] == 'clear-window' else [])
        result.append([values, rng.choice([0, 1, MAX]), *args])
    return result


def oracle(task, case):
    values, generation, *args = case
    if task['id'] == 'raise-floor':
        return [generation, [max(x, args[0]) for x in values]]
    start = args[0]
    end = args[1] if len(args) > 1 else len(values)
    return [generation, [0 if start <= i < end else x for i, x in enumerate(values)]]
