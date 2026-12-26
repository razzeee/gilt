"""Host-owned scalar tasks for the compact-proof hypothesis; no model trials yet."""
import itertools
import random

MAX = (1 << 64) - 1
TASKS = [
    dict(id='three-way-mean', kind='repair',
         params=[('a', 'u64'), ('b', 'u64'), ('c', 'u64')], returns='u64',
         requirement='Return floor((a+b+c)/3) over the full u64 domain. Intermediate executable arithmetic must not overflow. Preserve equal inputs exactly.',
         requires='true', ensures='result == (a + b + c) / 3',
         verus_requires='true', verus_ensures='r as int == (a as int + b as int + c as int) / 3',
         seed='(a + b + c) / 3',
         reference='a / 3 + b / 3 + c / 3 + (a % 3 + b % 3 + c % 3) / 3',
         examples=[(0, 0, 0), (1, 2, 3), (MAX, MAX, MAX)]),
    dict(id='rounded-rate', kind='repair',
         params=[('amount', 'u64')], returns='u64',
         requirement='Charge exactly ceil(amount * 7 / 10000), including amount zero and full-width amounts. Avoid overflow rather than saturating or silently approximating the fee.',
         requires='true', ensures='result == (amount * 7 + 9999) / 10000',
         verus_requires='true', verus_ensures='r as int == (amount as int * 7 + 9999) / 10000',
         seed='(amount * 7 + 9999) / 10000',
         reference='amount / 10000 * 7 + (amount % 10000 * 7 + 9999) / 10000',
         examples=[(0,), (1,), (10000,), (MAX,)]),
    dict(id='three-reservations', kind='repair',
         params=[('balance', 'u64'), ('a', 'u64'), ('b', 'u64'), ('c', 'u64'), ('frozen', 'bool')], returns='u64',
         requirement='Return remaining balance after admitting all three reservations atomically. Admit exactly when not frozen and their mathematical sum is <= balance; otherwise return the original balance. No partial debit or overflowing sum.',
         requires='true', ensures='result == if !frozen && a + b + c <= balance { balance - a - b - c } else { balance }',
         verus_requires='true', verus_ensures='r as int == if !frozen && a as int + b as int + c as int <= balance as int { balance as int - a as int - b as int - c as int } else { balance as int }',
         seed='if !frozen && a + b + c <= balance { balance - a - b - c } else { balance }',
         reference='if !frozen && a <= balance && b <= balance - a && c <= balance - a - b { balance - a - b - c } else { balance }',
         examples=[(100, 20, 30, 40, False), (100, 20, 30, 60, False), (100, 20, 30, 40, True), (MAX, MAX, 1, 0, False)]),
    dict(id='aligned-window', kind='repair',
         params=[('start', 'u64'), ('length', 'u64'), ('ceiling', 'u64')], returns='u64',
         requirement='Return the greatest multiple of 16 not exceeding min(start+length, ceiling), where start is 16-aligned and start <= ceiling. The addition is mathematical, not wrapping. The result must stay >= start.',
         requires='start <= ceiling && start % 16 == 0',
         ensures='result == (if start + length <= ceiling { start + length } else { ceiling }) / 16 * 16 && result >= start',
         verus_requires='start <= ceiling, start % 16 == 0',
         verus_ensures='r as int == (if start as int + length as int <= ceiling as int { start as int + length as int } else { ceiling as int }) / 16 * 16, r >= start',
         seed='(if start + length <= ceiling { start + length } else { ceiling }) / 16 * 16',
         reference='(if length <= ceiling - start { start + length } else { ceiling }) / 16 * 16',
         examples=[(0, 31, 100), (16, 32, 33), (MAX-15, MAX, MAX)]),
]

UNSUPPORTED = [
    dict(id='dynamic-reservation-batch', reason='Variable-length atomic admission requires vectors/loops; a three-element task is not coverage of this task.'),
    dict(id='atomic-retry-state', reason='A coupled balance/identity state result requires records/tuples; scalar projections do not establish application support.'),
]


def oracle(task, values):
    if task['id'] == 'three-way-mean':
        return sum(values)//3
    if task['id'] == 'rounded-rate':
        return (values[0]*7+9999)//10000
    if task['id'] == 'three-reservations':
        balance, a, b, c, frozen = values
        return balance-a-b-c if not frozen and a+b+c <= balance else balance
    if task['id'] == 'aligned-window':
        start, length, ceiling = values
        return min(start+length, ceiling)//16*16
    raise ValueError(task['id'])


def cases(task, hidden=False):
    rng = random.Random((20261019 if hidden else 20261018) + TASKS.index(task))
    boundary = [0, 1, 2, 3, 15, 16, 17, 9999, 10000, 10001, MAX//3, MAX//7, MAX-15, MAX-1, MAX]
    result = list(task['examples'])
    count = 2048 if hidden else 256
    for _ in range(count):
        row = [bool(rng.randrange(2)) if ty == 'bool' else
               rng.choice(boundary) if rng.randrange(2) else rng.randrange(MAX+1)
               for _, ty in task['params']]
        if task['id'] == 'aligned-window':
            row[0] = min(row[0], row[2])//16*16
        result.append(tuple(row))
    if hidden and task['id'] == 'three-way-mean':
        result.extend(itertools.product([0, 1, 2, MAX-2, MAX-1, MAX], repeat=3))
    return result
