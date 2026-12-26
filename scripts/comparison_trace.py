"""Atomicity screen: observable state after each event in a transaction history."""
import random

RULE = """Process a whole history. Equal-length a,b (0..64 words each). Initially epoch, pending
pair (p,q), used capacity all zero. For event i, opcode=a[i]%4, ticket=(a[i]/4)%4
(integer division). Decode payload b[i] as x=(b[i]/100)%10, y=(b[i]/10)%10, size=b[i]%10.
All inputs are u64. Opcode 2 CANCEL ignores ticket and payload, advances epoch modulo 4,
clears pending and used, status 0. For every other opcode reject a stale ticket first
(status 1). Opcode 0 REMEMBER: reject if pending exists or x,y are zero or equal (status 2);
otherwise store (x,y) in given order. Opcode 1 CONTINUE: require pending and (x,y) equals
pending in either order (else status 2); then require used+size<=6 (else status 3).
On acceptance clear pending and increase used by size. Opcode 3 COMPLETE clears pending,
even if empty, preserving used. All successes status 0. Every rejection preserves the ENTIRE
pre-event state. After EACH event append 10000*epoch+1000*p+100*q+10*used+status. Return
the list of snapshots. A cleared pending pair is (0,0)."""


def oracle(a,b):
    epoch, pending, used = 0, (), 0
    result = []
    for event, payload in zip(a,b,strict=True):
        kind, ticket = event % 4, event // 4 % 4
        x,y,n = payload//100%10,payload//10%10,payload%10
        status = 0
        if kind == 2:
            epoch, pending, used = (epoch+1)%4, (), 0
        elif ticket != epoch:
            status = 1
        elif kind == 0:
            if pending or not x or not y or x==y:
                status = 2
            else:
                pending = x,y
        elif kind == 3:
            pending = ()
        elif not pending or sorted(pending)!=sorted((x,y)):
            status = 2
        elif used+n>6:
            status = 3
        else:
            used += n
            pending = ()
        p,q = pending or (0,0)
        result.append(10000*epoch+1000*p+100*q+10*used+status)
    return result


def corpus(hidden):
    rng = random.Random(70013 if hidden else 9001)
    joined = [([0,1,1,1,2,4,3,5],[120,217,216,210,0,340,0,430]),
              ([],[]),([2]*4+[0,1],[0]*4+[120,210])]
    if hidden:
        joined = []
    while len(joined)<(64 if hidden else 20):
        a,b=[],[]
        epoch=0
        for _ in range(rng.randrange(1,65)):
            t = epoch if rng.randrange(4) else rng.randrange(4)
            op = rng.choices(range(4),weights=[4,5,1,1])[0]
            a.append(4*t+op)
            b.append(rng.choice([120,210,340,430,110,10])+rng.randrange(10))
            if op==2: epoch=(epoch+1)%4
        joined.append((a,b))
    return [(a,b,oracle(a,b)) for a,b in joined]


# A specification on packed snapshots rather than the oracle's mutable tuple.
SPEC = '''
spec fn next(s:int, a:int, b:int)->int {
    let e=s/10000%4; let p=s/1000%10; let q=s/100%10; let u=s/10%10;
    let op=a%4; let x=b/100%10; let y=b/10%10; let n=b%10;
    let base=s-s%10;
    if op==2 { ((e+1)%4)*10000 }
    else if a/4%4!=e {base+1}
    else if op==0 {
        if p!=0 || x==0 || y==0 || x==y {base+2}
        else {10000*e+1000*x+100*y+10*u}
    } else if op==3 {10000*e+10*u}
    else if p==0 || !((p==x && q==y)||(p==y && q==x)) {base+2}
    else if u+n>6 {base+3}
    else {10000*e+10*(u+n)}
}
spec fn model(a:Seq<u64>, b:Seq<u64>, n:int)->Seq<u64> decreases n {
    if n<=0 {Seq::empty()} else {
        let prev=model(a,b,n-1);
        let s=if n==1 {0int} else {prev.last() as int};
        prev.push(next(s,a[n-1] as int,b[n-1] as int) as u64)
    }
}
'''
COND = [('op==2','((e+1)%4)*10000'),('ticket!=e','base+1'),
        ('op==0 && (p!=0 || x==0 || y==0 || x==y)','base+2'),
        ('op==0','10000*e+1000*x+100*y+10*u'),('op==3','10000*e+10*u'),
        ('p==0 || !((p==x && q==y)||(p==y && q==x))','base+2'),
        ('u+n>6','base+3')]
FIELDS = dict(e='s/10000%4',p='s/1000%10',q='s/100%10',u='s/10%10',
              op='a[i]%4',ticket='a[i]/4%4',x='b[i]/100%10',y='b[i]/10%10',
              n='b[i]%10',base='s-s%10')


def reference(arm):
    import re
    def expr(s):
        if arm in ('rust','verus'):
            return s
        s=s.replace('&&',' and ').replace('||',' or ').replace('/','//')
        if arm=='mojo': return s.replace('!(', 'not (')
        s=re.sub(r'([ab])\[i\]',r'\1.get($i).ok_or(0)',s)
        s=re.sub(r'\bs\b','$s',s)
        return re.sub(r'(==|!=|[+*/%><-]+)',r' \1 ',s)
    definitions='\n'.join(f'{name} = {expr(value)}' for name,value in FIELDS.items())
    if arm=='mojo':
        from textwrap import indent
        step='\n'.join('var '+line for line in definitions.splitlines())
        for i,(cond,val) in enumerate(COND):
            step+=f'\n{"if" if not i else "elif"} {expr(cond)}:\n    s = {expr(val)}'
        return 'var out = List[UInt64]()\nvar s = UInt64(0)\nfor i in range(len(a)):\n'+indent(step+'\nelse:\n    s = 10000*e+10*(u+n)\nout.append(s)','    ')+'\nreturn out^'
    choice=' '.join(f'if {expr(c)} {{ {expr(v)} }} else' for c,v in COND)+' { '+expr('10000*e+10*(u+n)')+' }'
    if arm=='roc':
        return 'var $s = 0\nvar $out = []\nvar $i = 0\nwhile $i < a.len() {\n'+definitions+'\n$s = '+choice+'\n$out = $out.append($s)\n$i = $i + 1\n}\n$out'
    inv = ('''invariant i<=a.len(), a.len()==b.len(), out@==model(a@,b@,i as int),
        out.len()==i, s<40000, (if i==0 {s==0} else {s==out@.last()})
        decreases a.len()-i''' if arm=='verus' else '')
    defs='\n'.join('let '+line+';' for line in definitions.splitlines())
    return f'let mut out=Vec::<u64>::new(); let mut i=0usize; let mut s=0u64;\nwhile i<a.len() {inv} {{\n{defs}\ns={choice};\nout.push(s); i+=1;\n}}\nout'
