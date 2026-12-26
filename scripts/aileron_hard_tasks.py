"""Ordered-list workloads, independent Python reference and language fixtures."""
import random
from collections import Counter

MAX = 2**64 - 1
RULES = {
    'consume': 'A is pending calls; B is received results. Each result consumes at most one pending call of that ID, earliest pending occurrence first. Return the remaining calls in original order, including duplicates.',
    'reorder': 'A is pending IDs, B is result IDs in arrival order. Return, in pending order, the zero-based arrival position of each matched result. Match equal IDs FIFO one-to-one, skip missing calls and ignore excess results. Output positions, not IDs.',
    'batch': 'Atomically accept a result batch only when A is nonempty, has at most 32 calls, all IDs in A are unique and nonzero, and B is exactly a permutation of A. If any check fails return []; otherwise return B unchanged.',
    'retire': 'A is a history of pending IDs. Each occurrence in B retracts ONE occurrence from the END of the history for that ID. Return surviving IDs in history order. Excess retractions are ignored; zero is an ordinary ID.',
    'resume': 'A is an event log; ID 0 resets the round. Return only the first occurrence of each nonzero ID since the LAST reset, in order, excluding IDs seen anywhere in prior-history B. Reset does not clear B. No reset means the entire log.',
    'quota': 'A is proposed calls and B lists pre-existing reservations, one slot per occurrence. For each nonzero ID the total of existing plus newly accepted occurrences cannot exceed two. Admit the earliest proposals that fit, in A order; stop after 32 accepted calls globally. Never remove prior reservations.',
    'replay': 'A records state updates as alternating key,value words. Ignore a dangling final key. For keys requested in B return the value of their LAST complete update, once per distinct requested key in B order, skipping missing keys. Key/value zero and u64::MAX are valid.',
    'rounds': 'A is an event log of nonzero call IDs delimited by 0. Emit a round number (zero-based) for each CLOSED nonempty round whose call IDs are all unique and all occur in B. A 0 closes even an empty round and advances the round number. Ignore an unterminated tail; B duplicates do not require duplicate calls.',
}


def oracle(task, a, b):
    if task in ('consume', 'retire'):
        remaining = list(a)
        if task == 'retire':
            remaining.reverse()
        for x in b:
            if x in remaining:
                remaining.remove(x)
        return remaining if task == 'consume' else remaining[::-1]
    if task == 'reorder':
        slots = {}
        for i, x in enumerate(b):
            slots.setdefault(x, []).append(i)
        return [slots[x].pop(0) for x in a if slots.get(x)]
    if task == 'batch':
        valid = 0 < len(a) <= 32 and 0 not in a and len(set(a)) == len(a)
        return b if valid and sorted(a) == sorted(b) else []
    if task == 'resume':
        out = []
        for x in a:
            if not x:
                out.clear()
            elif x not in b and x not in out:
                out.append(x)
        return out
    if task == 'quota':
        slots, out = Counter(b), []
        for x in a:
            if x and slots[x] < 2 and len(out) < 32:
                slots[x] += 1
                out.append(x)
        return out
    if task == 'replay':
        mapping = dict(zip(a[::2], a[1::2]))
        return [mapping[x] for x in dict.fromkeys(b) if x in mapping]
    out, segment, number = [], [], 0
    for x in a:
        if x:
            segment.append(x)
        else:
            if segment and len(segment) == len(set(segment)) and set(segment) <= set(b):
                out.append(number)
            number += 1
            segment = []
    return out


def cases(task, hidden):
    rng = random.Random(19210 + list(RULES).index(task) + 909*hidden)
    fixed = [([], []), ([1, 2, 1], [1]), ([2, 1], [1, 2]),
             ([1, 4, 2, 0, 1, 5, 1], [2, 1, 3, 1]),
             ([0, 1, 0, 1, 1, 0, 2], [1, 2]), ([MAX, 0, MAX], [MAX]),
             (list(range(1, 33)), list(range(32, 0, -1))),
             (list(range(1, 34)), list(range(33, 0, -1)))]
    rows = [] if hidden else fixed
    for i in range(64 if hidden else 12):
        a = rng.choices([0, 1, 2, 3, MAX, 9], k=rng.randrange(12))
        b = rng.choices(a or [1], k=rng.randrange(12))
        if i%5 == 0:
            a = rng.sample(range(1, 200), rng.choice([1, 5, 32, 33, 64]))
            b = rng.sample(a, len(a))
        if i%5 == 1:
            b = [rng.randrange(6) for _ in range(9)]
        rows.append((a, b))
    return rows


# Protected prefix specification. The executable helpers below have proved specs.
SPEC = '''
spec fn freq(s: Seq<u64>, n: int, x: u64) -> int
    decreases n
{ if n <= 0 { 0 } else { freq(s,n-1,x) + if s[n-1]==x {1int} else {0int} } }
fn hits(s: &Vec<u64>, n: usize, x: u64) -> (r: usize)
    requires n <= s.len()
    ensures r == freq(s@,n as int,x), r <= n
{
    let mut j=0usize; let mut k=0usize;
    while j<n invariant j<=n, n<=s.len(), k<=j, k==freq(s@,j as int,x)
        decreases n-j
    { if s[j]==x { k+=1; } j+=1; } k
}
'''

# Step predicates expressed independently of the Python algorithms above.
# Specification-only names i, a, b, prev. Emit None, one scalar, or a batch.
EXTRA = {
    'reorder': '''spec fn pos(b:Seq<u64>, n:int, x:u64, rank:int)->int decreases n
{ if n<=0 {-1int} else if b[n-1]==x && freq(b,n-1,x)==rank {n-1} else {pos(b,n-1,x,rank)} }''',
    'batch': '''spec fn valid(a:Seq<u64>, b:Seq<u64>, n:int)->bool decreases n
{ n<=0 || (a[n-1]!=0 && freq(a,n-1,a[n-1])==0 && freq(b,b.len() as int,a[n-1])==1 && valid(a,b,n-1)) }''',
    'replay': '''spec fn last(a:Seq<u64>, n:int, x:u64)->int decreases n
{ if n<=0 {-1int} else if a[2*(n-1)]==x {2*n-1} else {last(a,n-1,x)} }''',
    'rounds': '''spec fn start(a:Seq<u64>, n:int)->int decreases n
{ if n<=0 {0int} else if a[n-1]==0 {n} else {start(a,n-1)} }
spec fn good(a:Seq<u64>, b:Seq<u64>, lo:int, n:int)->bool decreases n-lo
{ n<=lo || (freq(a,n-1,a[n-1])==freq(a,lo,a[n-1]) && freq(b,b.len() as int,a[n-1])>0 && good(a,b,lo,n-1)) }''',
}
CONDITION = {
    'consume': 'freq(a,i,a[i])>=freq(b,b.len() as int,a[i])',
    'retire': 'freq(a,a.len() as int,a[i])-freq(a,i,a[i])>freq(b,b.len() as int,a[i])',
    'quota': 'a[i]!=0 && prev.len()<32 && freq(a,i,a[i])+freq(b,b.len() as int,a[i])<2',
    'resume': 'a[i]!=0 && freq(a,a.len() as int,0)==freq(a,i,0) && freq(prev,prev.len() as int,a[i])==0 && freq(b,b.len() as int,a[i])==0',
    'reorder': 'pos(b,b.len() as int,a[i],freq(a,i,a[i]))>=0',
    'replay': 'freq(b,i,b[i])==0 && last(a,a.len() as int/2,b[i])>=0',
    'rounds': 'a[i]==0 && i>start(a,i) && good(a,b,start(a,i),i)',
}
VALUE = {'reorder':'pos(b,b.len() as int,a[i],freq(a,i,a[i])) as u64',
         'replay':'a[last(a,a.len() as int/2,b[i])]', 'rounds':'freq(a,i,0) as u64'}


def contract(task):
    if task == 'batch':
        return EXTRA[task], 'if 0<a.len()<=32 && a.len()==b.len() && valid(a@,b@,a.len() as int) {b@} else {Seq::<u64>::empty()}'
    axis = 'b' if task == 'replay' else 'a'
    spec = EXTRA.get(task, '') + '''
spec fn model(a:Seq<u64>, b:Seq<u64>, n:int)->Seq<u64> decreases n {
    if n<=0 { Seq::empty() } else {
        let i=n-1; let prev=model(a,b,i);
        if CONDITION { prev.push(VALUE) } else {prev}
    }
}'''.replace('CONDITION', CONDITION[task]).replace('VALUE', VALUE.get(task, 'a[i]'))
    return spec, f'model(a@,b@,{axis}.len() as int)'
