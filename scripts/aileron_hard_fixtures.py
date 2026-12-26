"""Compiler fixtures and positive controls for the ordered-list screen."""
from aileron_hard_tasks import SPEC, contract


def source(task, arm, body):
    if arm == 'roc':
        return '''module [decide]
hits : List(U64), U64, U64 -> U64
hits = |s, n, x| s.take_first(n).count_if(|v| v == x)
decide : List(U64), List(U64) -> List(U64)
decide = |a, b| {
''' + body + '\n}\n'
    if arm == 'rust':
        return '''fn hits(s: &Vec<u64>, n: usize, x: u64) -> usize {
    s[..n].iter().filter(|v| **v == x).count()
}
fn decide(a: &Vec<u64>, b: &Vec<u64>) -> Vec<u64> {
''' + body + '\n}\n'
    spec, post = contract(task)
    return ('use vstd::prelude::*;\nverus! {\n' + SPEC + spec +
            '\nfn decide(a: &Vec<u64>, b: &Vec<u64>) -> (r: Vec<u64>)\n'
            'requires a.len() <= 64, b.len() <= 64,\nensures r@ == (' +
            post + '),\n{\n' + body + '\n}\n}\n')


RUST_STEPS = {
    'consume': 'if hits(a,i,x)>=hits(b,b.len(),x) {out.push(x);}',
    'retire': 'if hits(a,a.len(),x)>hits(a,i,x)+hits(b,b.len(),x) {out.push(x);}',
    'quota': 'if x!=0 && out.len()<32 && hits(a,i,x)+hits(b,b.len(),x)<2 {out.push(x);}',
    'resume': 'if x!=0 && hits(a,a.len(),0)==hits(a,i,0) && hits(&out,out.len(),x)==0 && hits(b,b.len(),x)==0 {out.push(x);}',
    'batch': 'if x==0 || hits(a,i,x)!=0 || hits(b,b.len(),x)!=1 {return Vec::new();}',
    'reorder': '''let rank=hits(a,i,x); let mut j=0usize; let mut p=65usize;
while j<b.len() INNER {
    if b[j]==x && hits(b,j,x)==rank {p=j;} j+=1;
} if p!=65 {out.push(p as u64);}''',
    'replay': '''let mut j=0usize; let mut p=65usize;
while j<a.len()/2 INNER {
    if a[2*j]==x {p=2*j+1;} j+=1;
} if hits(b,i,x)==0 && p!=65 {out.push(a[p]);}''',
    'rounds': '''let mut lo=0usize; let mut j=0usize;
while j<i FIRST { if a[j]==0 {lo=j+1;} j+=1; }
j=lo; let mut ok=true;
while j<i INNER {
    let y=a[j]; ok=ok && hits(a,j,y)==hits(a,lo,y) && hits(b,b.len(),y)>0; j+=1;
} if x==0 && i>lo && ok {out.push(hits(a,i,0) as u64);}''',
}
INVARIANTS = {
    'reorder': 'j<=b.len(), b.len()<=64, (if p==65 {-1int} else {p as int})==pos(b@,j as int,x,rank as int), p==65 || p<j decreases b.len()-j',
    'replay': 'j<=a.len()/2, a.len()<=64, (if p==65 {-1int} else {p as int})==last(a@,j as int,x), p==65 || p<2*j decreases a.len()/2-j',
    'rounds': 'lo<=j<=i, i<a.len()<=64, ok==good(a@,b@,lo as int,j as int) decreases i-j',
}


def rust_reference(task, proof):
    def annotation(text):
        return 'invariant ' + text if proof else ''
    axis = 'b' if task == 'replay' else 'a'
    init = 'let mut out=Vec::<u64>::new();'
    inv = f'out@==model(a@,b@,i as int), i<={axis}.len(), a.len()<=64, b.len()<=64'
    end = 'out'
    step = RUST_STEPS[task]
    if task == 'batch':
        init = 'if a.len()==0 || a.len()>32 || a.len()!=b.len() {return Vec::new();} let mut ok=true;'
        inv = 'i<=a.len(), ok==valid(a@,b@,i as int)'
        step = 'ok=ok && x!=0 && hits(a,i,x)==0 && hits(b,b.len(),x)==1;'
        end = 'if ok {b.clone()} else {Vec::new()}'
    step = step.replace('FIRST', annotation('lo<=j<=i, i<a.len(), lo==start(a@,j as int) decreases i-j'))
    step = step.replace('INNER', annotation(INVARIANTS.get(task, '')))
    return (f'{init} let mut i=0usize;\nwhile i<{axis}.len() ' +
            annotation(inv + f' decreases {axis}.len()-i') +
            f' {{\nlet x={axis}[i]; {step}\ni+=1;\n}}\n{end}')


def roc_reference(task):
    axis = 'b' if task == 'replay' else 'a'
    steps = {
        'consume': 'hits(a, $i, x) >= hits(b, b.len(), x)',
        'retire': 'hits(a, a.len(), x) > hits(a, $i, x) + hits(b, b.len(), x)',
        'quota': 'x != 0 and $out.len() < 32 and hits(a, $i, x) + hits(b, b.len(), x) < 2',
        'resume': 'x != 0 and hits(a, a.len(), 0) == hits(a, $i, 0) and !$out.contains(x) and !b.contains(x)',
    }
    step = {
        'batch': 'if x == 0 or hits(a, $i, x) != 0 or hits(b, b.len(), x) != 1 { return [] }',
        'reorder': '''var $j = 0
while $j < b.len() {
    if b.get($j).ok_or(0) == x and hits(b, $j, x) == hits(a, $i, x) { $out = $out.append($j) }
    $j = $j + 1
}''',
        'replay': '''var $j = 0
var $p = 65
while $j < a.len() // 2 {
    if a.get(2 * $j).ok_or(0) == x { $p = 2 * $j + 1 }
    $j = $j + 1
}
if $p != 65 and hits(b, $i, x) == 0 { $out = $out.append(a.get($p).ok_or(0)) }''',
        'rounds': '''var $lo = 0
var $j = 0
while $j < $i {
    if a.get($j).ok_or(0) == 0 { $lo = $j + 1 }
    $j = $j + 1
}
$j = $lo
var $ok = True
while $j < $i {
    y = a.get($j).ok_or(0)
    $ok = $ok and hits(a, $j, y) == hits(a, $lo, y) and b.contains(y)
    $j = $j + 1
}
if x == 0 and $i > $lo and $ok { $out = $out.append(hits(a, $i, 0)) }''',
    }.get(task, f'if {steps.get(task)} {{ $out = $out.append(x) }}')
    init = 'var $out = []'
    if task == 'batch':
        init = 'if a.len() == 0 or a.len() > 32 or a.len() != b.len() { return [] }'
    return (init + f'\nvar $i = 0\nwhile $i < {axis}.len() {{\n'
            f'x = {axis}.get($i).ok_or(0)\n{step}\n$i = $i + 1\n}}\n' +
            ('b' if task == 'batch' else '$out'))
