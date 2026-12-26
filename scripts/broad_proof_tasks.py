"""Three algorithm families and independently checked authored contracts."""
import random

MAX = 2**64-1
TASKS = [
    dict(id='truncate-prefix', params='values: State, keep: usize', args='State { values, generation }, keep',
         extra='let keep: usize=p.next().unwrap().parse().unwrap();',
         requirement='Truncate the vector to min(keep, original length) by popping in a while loop. Preserve the retained prefix and generation. keep can exceed the length.',
         requires='true',
         ensures='model(r).items.len() == if keep < model(values).items.len() { keep as int } else { model(values).items.len() as int }, model(r).generation == model(values).generation, forall|j: int| 0 <= j < model(r).items.len() ==> model(r).items[j] == model(values).items[j]',
         reference='''let ghost original = model(values);
let mut out = values;
while out.values.len() > keep
    invariant
        out.generation == original.generation,
        out.values.len() <= original.items.len(),
        out.values.len() >= if keep < original.items.len() { keep as int } else { original.items.len() as int },
        forall|j: int| 0 <= j < out.values.len() ==> out.values@[j] == original.items[j],
    decreases out.values.len(),
{
    out.values.pop();
}
out''', loops=1),
    dict(id='prefix-maxima', params='values: State', args='State { values, generation }', extra='',
         requirement='Return prefix maxima: output[i] is the maximum of input[0..=i]. Preserve length and generation, including empty vectors and full u64 values. Use an outer while loop and an inner while loop scanning the prefix for each output.',
         requires='true',
         ensures='model(r).items.len() == model(values).items.len(), model(r).generation == model(values).generation, forall|i: int| 0 <= i < model(r).items.len() ==> maximum(model(values).items, i, model(r).items[i])',
         reference='''let mut out: Vec<u64> = Vec::new();
let mut i: usize = 0;
while i < values.values.len()
    invariant
        i <= values.values.len(),
        out.len() == i,
        forall|k: int| 0 <= k < out.len() ==> maximum(values.values@, k, out@[k]),
    decreases values.values.len() - i,
{
    let mut best = values.values[0];
    let mut j: usize = 0;
    while j <= i
        invariant
            i < values.values.len(),
            j <= i + 1,
            forall|k: int| 0 <= k < j ==> best >= values.values@[k],
            exists|k: int| 0 <= k <= i && best == values.values@[k],
        decreases i + 1 - j,
    {
        if values.values[j] > best { best = values.values[j]; }
        j += 1;
    }
    out.push(best);
    i += 1;
}
State { values: out, generation: values.generation }''', loops=2),
    dict(id='append-revision', params='values: State, item: u64', args='State { values, generation }, item',
         extra='let item: u64=p.next().unwrap().parse().unwrap();',
         requirement='Append item and increment generation together, unless generation is u64::MAX, in which case return the entire original state unchanged. Preserve all original vector elements. Precondition: original vector length is below usize::MAX.',
         requires='values.values.len() < usize::MAX',
         ensures='model(r).generation == if model(values).generation == u64::MAX { model(values).generation as int } else { model(values).generation + 1 }, model(r).items.len() == model(values).items.len() + if model(values).generation == u64::MAX { 0int } else { 1int }, forall|j: int| 0 <= j < model(values).items.len() ==> model(r).items[j] == model(values).items[j], model(values).generation < u64::MAX ==> model(r).items.last() == item',
         reference='''if values.generation == u64::MAX { return values; }
let mut out = values;
out.values.push(item);
out.generation += 1;
out''', loops=0),
]


def source(task, arm, body):
    assert arm == 'verus'
    contract = task.get('authored_contract', task['ensures'])
    return f'''use vstd::prelude::*;
verus! {{
struct State {{ values: Vec<u64>, generation: u64 }}
struct Model {{ items: Seq<u64>, generation: u64 }}
spec fn model(s: State) -> Model {{ Model {{ items: s.values@, generation: s.generation }} }}
spec fn maximum(xs: Seq<u64>, end: int, value: u64) -> bool {{
    (forall|j: int| 0 <= j <= end ==> value >= xs[j]) &&
    (exists|j: int| 0 <= j <= end && value == xs[j])
}}
fn candidate({task['params']}) -> (r: State)
    requires {task['requires']},
    ensures {contract},
{{
{body}
}}
fn check_contract({task['params']}) -> (r: State)
    requires {task['requires']},
    ensures {task['ensures']},
{{ candidate({', '.join(p.split(':')[0].strip() for p in task['params'].split(','))}) }}
}}
'''


def visible_source(task, body, authoring):
    code = source(dict(task, authored_contract='true') if authoring else task, 'verus', body)
    return code[:code.index('fn check_contract(')] + '}\n'


def driver(task):
    return '''fn main() { use std::io::BufRead;
for line in std::io::stdin().lock().lines() { let line=line.unwrap(); let mut p=line.split_whitespace();
let n: usize=p.next().unwrap().parse().unwrap();
let values: Vec<u64>=(0..n).map(|_|p.next().unwrap().parse().unwrap()).collect();
let generation: u64=p.next().unwrap().parse().unwrap();
''' + task['extra'] + f'let r=candidate({task["args"]}); println!("[{{}},{{:?}}]", r.generation, r.values);' + '}}\n'


def cases(task, hidden=False):
    rng = random.Random(20261022+TASKS.index(task)+(100 if hidden else 0))
    result = []
    for _ in range(256 if hidden else 48):
        values = [rng.choice([0, 1, MAX, rng.randrange(MAX+1)]) for _ in range(rng.randrange(17))]
        row = [values, rng.choice([0, 1, MAX-1, MAX])]
        if task['id'] == 'truncate-prefix':
            row += [rng.randrange(24)]
        elif task['id'] == 'append-revision':
            row += [rng.choice([0, 1, MAX, rng.randrange(MAX+1)])]
        result.append(row)
    return result


def oracle(task, case):
    values, generation, *args = case
    if task['id'] == 'truncate-prefix':
        return [generation, values[:args[0]]]
    if task['id'] == 'prefix-maxima':
        return [generation, [max(values[:i+1]) for i in range(len(values))]]
    return [generation, values] if generation == MAX else [generation+1, values+[args[0]]]
