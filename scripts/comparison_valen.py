"""Valen policy bodies with C-backed list primitives; the native array control aborts."""
import argparse
from concurrent.futures import ThreadPoolExecutor
import hashlib
import json
from pathlib import Path
import re
import shutil
import subprocess
import tempfile

from comparison_extension import MODEL, OUT, corpus, good, write
from aileron_hard_tasks import RULES
import comparison_trace as trace
from model_transport import generate

IMAGE = 'localhost/proof-valen-compare'
IMPORTS = '\n'.join('import v.builtins.'+name+'.*;' for name in ('arith','drop','implicit_clone','logic'))
HEADER = IMPORTS+'''
extern func length(h int) int;
extern func datum(h int, i int) i64;
extern func appendword(x i64);
extern func clearout();
extern func wordmod(x i64, modulus int) int;
func hits(h int, n int, x i64) int {
  j = 0;
  k = 0;
  while (j < n) {
    if (datum(h,j) == x) { set k = k + 1; }
    set j = j + 1;
  }
  return __copy_prim(&k);
}
func decide(a int, b int) {
'''
DRIVER = '''
extern func loadrow() int;
extern func emitrow();
exported func main() int {
  while (loadrow() == 1) { decide(1,2); emitrow(); }
  return 0;
}
'''
HOST = r'''
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <inttypes.h>
static uint64_t words[4][64];
static int32_t lengths[4];
int32_t main_loadrow(void) {
  for (int h=1; h<=2; h++) {
    if (scanf("%d", &lengths[h])!=1) { if (h==1 && feof(stdin)) return 0; abort(); }
    if (lengths[h]<0 || lengths[h]>64) abort();
    for (int i=0; i<lengths[h]; i++)
      if (scanf("%" SCNu64, &words[h][i])!=1) abort();
  }
  lengths[3]=0; return 1;
}
int32_t main_length(int32_t h) { if (h<1 || h>3) abort(); return lengths[h]; }
int64_t main_datum(int32_t h,int32_t i) {
  if(i<0 || i>=main_length(h)) abort();
  return (int64_t)words[h][i];
}
void main_appendword(int64_t x) {
  if(lengths[3]>=64) abort();
  words[3][lengths[3]++]=(uint64_t)x;
}
void main_clearout(void) {lengths[3]=0;}
int32_t main_wordmod(int64_t x,int32_t modulus) {
  if (modulus<=0) abort();
  return (uint64_t)x % modulus;
}
void main_emitrow(void) {
  putchar('[');
  for(int i=0;i<lengths[3];i++) printf("%s%" PRIu64,i?", ":"",words[3][i]);
  puts("]");
}
'''
STEPS = {
    'consume': 'if (hits(a,i,x) >= hits(b,length(b),x)) { appendword(x); }',
    'retire': 'if (hits(a,length(a),x) > hits(a,i,x) + hits(b,length(b),x)) { appendword(x); }',
    'quota': 'if (x != 0i64 and length(3) < 32 and hits(3,length(3),x) + hits(b,length(b),x) < 2) { appendword(x); }',
    'resume': 'if (x == 0i64) { clearout(); } else if (hits(3,length(3),x) == 0 and hits(b,length(b),x) == 0) { appendword(x); }',
    'reorder': '''j = 0;
while (j < length(b)) {
  if (datum(b,j) == x and hits(b,j,x) == hits(a,i,x)) { appendword(i64(j)); }
  set j = j + 1;
}''',
    'batch': '''if (x == 0i64 or hits(a,i,x) != 0 or hits(b,length(b),x) != 1) {return clearout();}
appendword(datum(b,i));''',
    'replay': '''if (hits(b,i,x) == 0) {
  j = 0; found = false; value = 0i64;
  while (j + 1 < length(a)) {
    if (datum(a,j) == x) {set found = true; set value = datum(a,j + 1);}
    set j = j + 2;
  }
  if (found) { appendword(value); }
}''',
    'rounds': '''if (x == 0i64) {
  if (valid and start < i) { appendword(i64(number)); }
  set number = number + 1; set start = i + 1; set valid = true;
} else {
  set valid = valid and hits(a,i,x) == hits(a,start,x) and hits(b,length(b),x) > 0;
}''',
}


def reference(t):
    pre={'batch':'if (length(a) == 0 or length(a) > 32 or length(a) != length(b)) {return clearout();}',
         'rounds':'start = 0; number = 0; valid = true;'}.get(t,'')
    if t=='trace':
        fields = dict(trace.FIELDS,op='mod(cmd,4)',ticket='cmd / 4',x='payload / 100',
                      y='mod(payload / 10,10)',n='mod(payload,10)',e='s / 10000',
                      p='mod(s / 1000,10)',q='mod(s / 100,10)',u='mod(s / 10,10)',base='s - mod(s,10)')
        defs=' '.join(k+' = '+v+';' for k,v in fields.items())
        choice=' '.join('if ('+c.replace('&&',' and ').replace('||',' or ').replace('!(','not (')+') { '+v.replace('((e+1)%4)','mod(e + 1,4)')+' } else' for c,v in trace.COND)
        text=('s = 0; i = 0; while (i < length(a)) {cmd = wordmod(datum(a,i),16); '
              'payload = wordmod(datum(b,i),1000); '+defs+' set s = '+choice+
              ' { 10000*e+10*(u+n) }; appendword(i64(s)); set i = i + 1; }')
        return re.sub(r'(==|!=|[+*><])',r' \1 ',text)
    axis='b' if t=='replay' else 'a'
    return pre+f'\ni = 0; while (i < length({axis})) {{\nx = datum({axis},i);\n'+STEPS[t]+'\nset i = i + 1;\n}'


def grade(task,body):
    if not isinstance(body,str) or len(body)>24000 or re.search(r'\b(extern|import|loadrow|emitrow|exported|func)\b|#!',body):
        return {'stage':'scope'}
    depth=0
    for c in body:
        depth+=(c=='{')-(c=='}')
        if depth<0: break
    if depth: return {'stage':'scope'}
    with tempfile.TemporaryDirectory(dir='/tmp/opencode') as tmp:
        w=Path(tmp)
        (w/'src/native').mkdir(parents=True)
        (w/'src/main.vale').write_text(HEADER+body+'\n}\n'+DRIVER)
        (w/'src/native/host.c').write_text(HOST)
        cmd=['podman','run','--rm','--pull=never','--network=none','--read-only','--cap-drop=ALL',
             '--security-opt=no-new-privileges','--pids-limit=96','--memory=2g','--ulimit','cpu=40:40',
             '--ulimit','core=0:0','--ulimit','stack=67108864:67108864','-v',f'{tmp}:/work:Z',
             '--entrypoint','/usr/local/bin/valec',IMAGE,'build','--no-std',
             '--builtins-dir-override','/Vale/Backend/builtins','--clang-override','/usr/bin/clang-21','main=src']
        built=subprocess.run(cmd,capture_output=True,text=True,timeout=60)
        if built.returncode:
            return {'stage':'compiler crash' if built.returncode in (134,139) or (built.returncode==101 and 'parse_function failed' not in built.stderr) else 'build',
                    'diagnostic':(built.stdout+built.stderr)[-3500:]}
        # A fresh namespace for each corpus; the program cannot access the oracle.
        from calibration_sandbox import run
        from comparison_extension import RUST,VERUS
        result={'stage':'behavior'}
        for label,rows in corpus(task).items():
            data=''.join(' '.join(map(str,[len(a),*a,len(b),*b]))+'\n' for a,b,_ in rows)
            log=run(w,['./build/main'],RUST,VERUS,stdin=data)
            lines=log['stdout'].splitlines()
            result[label]=not log['exit'] and lines==[str(y) for _,_,y in rows]
            if not result[label]:
                index=next((i for i,(_,_,y) in enumerate(rows) if lines[i:i+1]!=[str(y)]),0)
                result[label+'_error']=[rows[index],lines[index:index+1],log['exit'],log['stderr'][-400:]]
        return result


def trial(row):
    rep,task=row
    d=OUT/f'{rep}-{task}-valen-adapter'
    d.mkdir()
    rule=trace.RULE if task=='trace' else RULES[task]
    prompt=('Implement only the body of decide in Valen. Return JSON {"body":"..."} only. '
            'No external dependencies, new functions or I/O. Inputs a,b are read-only list handles '
            '(0..64 elements); list 3 is the initially empty output. Fill it using appendword; clearout '
            'resets it. datum(h,i) returns the i64 bit pattern of the u64 word; IDs compare by equality. '
            'wordmod(x,m) computes unsigned x % positive int m. i64(i) converts an int position. '
            'Use set i = i + 1; while (condition) { ... }, and/or, and semicolons. '+rule+'\n'+
            HEADER+'BODY\n}\nPublic examples (a,b,expected):\n'+str(corpus(task)['public'][:6]))
    for i in (1,2):
        (d/f'prompt-{i}.txt').write_text(prompt)
        try:
            resp=generate(shutil.which('opencode'),MODEL,prompt,240,d/f'transport-{i}.json')
        except RuntimeError as err:
            write(d/f'grade-{i}.json',{'stage':'transport','diagnostic':str(err)})
            break
        write(d/f'response-{i}.json',resp)
        try:
            g=grade(task,json.loads(resp['text'])['body'])
        except (ValueError,TypeError,KeyError):
            g={'stage':'format'}
        except (subprocess.TimeoutExpired,TimeoutError):
            g={'stage':'timeout'}
        write(d/f'grade-{i}.json',g)
        if good(g,False): break
        prompt+='\nPrevious submission:\n'+resp['text']+'\nPublic rejection:\n'+json.dumps({k:v for k,v in g.items() if not k.startswith('hidden')})[:8000]+'\nRepair once.'


def main():
    p=argparse.ArgumentParser()
    p.add_argument('--trials',action='store_true')
    args=p.parse_args()
    tasks=[*RULES,'trace']
    schedule=[(r,t) for r in range(2) for t in tasks]
    manifest={'schedule':schedule,'source':hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),
              'image':subprocess.check_output(['podman','image','inspect','--format','{{.Id}}',IMAGE],text=True).strip()}
    if not args.trials:
        for t in tasks:
            pos,neg=grade(t,reference(t)),grade(t,'clearout();')
            write(OUT/f'controls-{t}-valen-adapter.json',{'reference':pos,'empty':neg})
            if not good(pos) or neg.get('public') is not False or neg.get('hidden') is not False:
                raise SystemExit(f'{t}: {pos} / {neg}')
        write(OUT/'freeze-valen-adapter.json',manifest)
    else:
        assert json.loads((OUT/'freeze-valen-adapter.json').read_text())==json.loads(json.dumps(manifest))
        with ThreadPoolExecutor(3) as pool:
            list(pool.map(trial,schedule))


if __name__=='__main__': main()
