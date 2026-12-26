"""Matched pure search-policy edits, with independent public and withheld grades."""
import hashlib
import itertools
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile
from concurrent.futures import ThreadPoolExecutor
from textwrap import indent

from calibration_sandbox import run
from comparison_extension import MODEL, ROC, ROOT, RUST, SDK, VERUS
from comparison_valen import IMAGE
from model_transport import generate

OUT = ROOT / 'evidence/frontend-search-matrix'
NPM = ROOT / 'target/frontend-matrix'
NODE = Path(shutil.which('node')).resolve().parent.parent
JS = ['/toolchain/bin/node', '--disable-wasm-trap-handler']
ELM = NPM / 'node_modules/@elm_binaries/linux_x64/elm'
WEB = ROOT / 'target/debug/gilt-web'
ARMS = ['elm','typescript','proof-web','rust','verus','roc','mojo','valen']
RULES = {
    'publish': 'Publish a successful completion exactly when the search is Loading and the ticket matches its epoch. Idle never publishes.',
    'pending': 'After processing a failed completion, report whether a search remains pending. Idle stays idle. A stale failure leaves a Loading request pending. A matching failure leaves it pending only if retry is enabled.',
}
PUBLIC = [(False,1,1,False),(True,1,1,False),(True,2,1,False),(True,2,2,True)]
HIDDEN = [r for r in itertools.product((False,True),(0,1,2,7,255),(0,1,2,7,255),(False,True)) if r not in PUBLIC]
ROWS = PUBLIC + HIDDEN


def oracle(task,row):
    active,epoch,ticket,retry=row
    if not active: return False
    if task=='publish': return epoch==ticket
    return True if epoch!=ticket else retry


def expression(task,arm,edit='reference'):
    # Controls: a value of the wrong type, or a well-typed ticket-7 regression.
    if edit=='type': return '"bad"'
    eq='epoch == ticket' if task=='publish' else '(epoch != ticket || retry)'
    if edit=='semantic': eq=f'({eq}) && ticket != 7'
    if arm in ('elm','roc'):
        if arm=='elm': eq=eq.replace('!=','/=')
        else: eq=eq.replace('||','or').replace('&&','and')
        return ('case state of\n    Idle _ -> False\n    Loading epoch -> '+eq if arm=='elm'
                else 'match state {\n    Idle(_) => False\n    Loading(epoch) => '+eq+'\n}')
    if arm=='typescript':
        return 'state.tag === "Loading" && '+eq.replace('epoch','state.epoch').replace('==','===').replace('!=','!==')
    if arm=='rust':
        return 'match state { State::Idle(_) => false, State::Loading(epoch) => '+eq+' }'
    e='active && '+eq
    if arm=='proof-web': return e.replace('==','===').replace('!=','!==').replace('7','7n')
    if arm=='mojo': return e.replace('&&','and').replace('||','or')
    if arm=='valen': return e.replace('&&','and').replace('||','or').replace('retry','__copy_prim(&retry)')
    return e


def fixture(t,a,e):
    if a=='elm':
        return ('type State = Idle Int | Loading Int\n\ndecide : State -> Int -> Bool -> Bool\n'
                'decide state ticket retry =\n'+indent(e,'    '))
    if a=='roc':
        return 'module [decide]\nState : [Idle(U64), Loading(U64)]\ndecide : State, U64, Bool -> Bool\ndecide = |state,ticket,retry| {\n'+e+'\n}\n'
    if a=='typescript':
        return ('type State = {tag:"Idle";epoch:number} | {tag:"Loading";epoch:number};\n'
                'export function decide(state:State,ticket:number,retry:boolean):boolean {return '+e+';}')
    if a=='rust':
        return 'enum State { Idle(u8), Loading(u8) }\nfn decide(state:State,ticket:u8,retry:bool)->bool {\n'+e+'\n}'
    if a=='verus':
        return ('use vstd::prelude::*;\nverus! {\nfn decide(active:bool,epoch:u8,ticket:u8,retry:bool)->(r:bool)\n'
                'ensures r == ('+expression(t,a)+')\n{\n'+e+'\n}\n}')
    if a=='proof-web':
        return ('export function decide(active:boolean,epoch:u8,ticket:u8,retry:boolean):boolean {\n'
                'ensures(result === ('+expression(t,a)+'));\nreturn '+e+';\n}')
    if a=='mojo':
        return 'def decide(active: Bool, epoch: UInt8, ticket: UInt8, retry: Bool) -> Bool:\n'+indent('return '+e,'    ')
    return 'import v.builtins.arith.*;\nimport v.builtins.logic.*;\nimport v.builtins.implicit_clone.*;\nimport v.builtins.drop.*;\nfunc decide(active bool, epoch int, ticket int, retry bool) bool {return '+e+';}'


def call(a,row):
    active,epoch,ticket,retry=row
    high=a in ('elm','roc','mojo')
    flag=lambda b: str(b) if high else str(b).lower()
    tag='Loading' if active else 'Idle'
    if a=='elm': return f'decide ({tag} {epoch}) {ticket} {flag(retry)}'
    if a=='typescript': return f'decide({{tag:"{tag}",epoch:{epoch}}},{ticket},{flag(retry)})'
    if a in ('rust','roc'): return f'decide({"State::" if a=="rust" else ""}{tag}({epoch}),{ticket},{flag(retry)})'
    suffix='n' if a=='proof-web' else ''
    return f'decide({flag(active)},{epoch}{suffix},{ticket}{suffix},{flag(retry)})'


def save(p,data): p.write_text(json.dumps(data,indent=2)+'\n')


def grade(t,a,e):
    if not isinstance(e,str) or len(e)>5000 or re.search(r'\b(?:assume|admit|unsafe|extern|import|debug|Debug|todo|external_call|eval|process|require|console)\b|#|`',e):
        return {'stage':'scope'}
    depth=0
    for c in e:
        depth+=(c=='{')-(c=='}')
        if depth<0: break
    if depth: return {'stage':'scope'}
    src=fixture(t,a,e)
    calls=[call(a,row) for row in ROWS]
    with tempfile.TemporaryDirectory(dir='/tmp/opencode') as tmp:
        w=Path(tmp)
        def sb(cmd,tools=RUST,libs=VERUS,extra=None):
            return run(w,cmd,tools,libs,extra)
        def error(stage,r):
            return {'stage':stage,'diagnostic':(r['stdout']+r['stderr'])[:2500]}
        if a=='roc':
            # Test actual booleans against the oracle, without reporting hidden diagnostics to repairs.
            results={}
            for name,rows in [('public',PUBLIC),('hidden',HIDDEN)]:
                checks=[f'expect {call(a,row)} == {oracle(t,row)}' for row in rows]
                (w/'Policy.roc').write_text(src+'\n'+'\n'.join(checks)+'\n')
                r=sb(['/proof-eval','test','--no-cache','Policy.roc'],extra=ROC)
                log=r['stdout']+r['stderr']
                if f'All ({len(rows)}) tests passed' in log and r['exit'] in (0,2): results[name]=True
                elif '0 compiler errors' in log: results[name]=False
                else: return error('compile',r) if name=='public' else {'stage':'hidden-build','public':results['public']}
            return dict(results,stage='executed')
        if a=='elm':
            (w/'elm.json').write_text(json.dumps({'type':'application','source-directories':['.'],'elm-version':'0.19.1','dependencies':{'direct':{'elm/core':'1.0.5','elm/json':'1.1.3'},'indirect':{}},'test-dependencies':{'direct':{},'indirect':{}}}))
            (w/'Main.elm').write_text('port module Main exposing (main)\nimport Platform\nport report : List Bool -> Cmd msg\n'+src+'\nmain : Program () () Never\nmain = Platform.worker { init = \\_ -> ( (), report [ '+', '.join(calls)+' ] ), update = \\msg _ -> never msg, subscriptions = \\_ -> Sub.none }\n')
            # Elm writes locks in ELM_HOME; copy only its registry and required packages.
            home=w/'cache/0.19.1/packages'
            home.mkdir(parents=True)
            cache=Path.home()/'.elm/0.19.1/packages'
            shutil.copy(cache/'registry.dat',home)
            for pkg in ('elm/core/1.0.5','elm/json/1.1.3'): shutil.copytree(cache/pkg,home/pkg)
            r=sb(['env','ELM_HOME=/work/cache','/proof-eval','make','Main.elm','--output=elm.js','+RTS','-N1','-M512m','-RTS'],extra=ELM)
            if r['exit']: return error('compile',r)
            (w/'drive.cjs').write_text("require('./elm.js').Elm.Main.init({flags:null}).ports.report.subscribe(xs=>console.log(xs.map(Number).join('')));")
            r=sb(JS+['drive.cjs'],NODE)
        elif a in ('typescript','proof-web'):
            if a=='typescript':
                (w/'policy.ts').write_text(src)
                r=sb(JS+['/verus/node_modules/typescript/bin/tsc','--strict','--target','ES2022','--module','ES2022','--skipLibCheck','policy.ts'],NODE,NPM)
                if r['exit']: return error('compile',r)
                (w/'policy.js').rename(w/'policy.mjs')
            else:
                (w/'policy.vts').write_text(src)
                shutil.copy(OUT/(t+'.baseline.json'),w/'baseline')
                r=sb(['env','GILT_Z3=/verus/z3','/proof-eval','build','policy.vts','baseline','policy.mjs'],extra=WEB)
                if r['exit']:
                    if not r['stdout'].strip(): return error('compile',r)
                    ds=json.loads(r['stdout'])['diagnostics']
                    return {'stage':'proof' if any(d.get('counterexample') for d in ds) else 'compile','diagnostic':ds}
            (w/'drive.mjs').write_text("import {decide} from './policy.mjs';console.log(["+','.join(calls)+"].map(Number).join(''));")
            r=sb(JS+['drive.mjs'],NODE)
        elif a in ('rust','verus'):
            (w/'main.rs').write_text(src+'\nfn main(){ for b in ['+','.join(calls)+'] {print!("{}",b as u8);} }')
            cmd=['/toolchain/bin/rustc'] if a=='rust' else ['/verus/rust_verify','--no-cheating','--compile']
            r=sb(cmd+['main.rs','-o','program'])
            if r['exit']: return error('proof' if 'postcondition not satisfied' in r['stderr'] else 'compile',r)
            if a=='verus' and ' verified, 0 errors' not in r['stdout']: raise RuntimeError(r)
            r=sb(['./program'])
        elif a=='mojo':
            (w/'ld').symlink_to('/usr/bin/ld.bfd')
            (w/'main.mojo').write_text(src+'\n\ndef main():\n'+'\n'.join(f'    print(Int({c}), end="")' for c in calls))
            r=sb(['env','PATH=/work:/toolchain/bin:/usr/bin','MODULAR_MOJO_MAX_PACKAGE_ROOT=/toolchain','MODULAR_MOJO_MAX_IMPORT_PATH=/toolchain/lib/mojo','/toolchain/bin/mojo','build','main.mojo','-o','program'],SDK,SDK)
            if r['exit']: return error('compile',r)
            r=sb(['./program'],SDK,SDK)
        else:
            (w/'src/native').mkdir(parents=True)
            (w/'src/native/host.c').write_text('#include <stdio.h>\nvoid main_emit(int n){putchar(48+n);}')
            (w/'src/main.vale').write_text(src+'\nextern func emit(n int);\nexported func main() int {\n'+'\n'.join('emit(if ('+c+') {1} else {0});' for c in calls)+'\nreturn 0;\n}')
            cmd=['podman','unshare','sh','-ec',
                 'root=$(podman image mount "$1"); ulimit -c 0; ulimit -t 40; ulimit -s 65536; '
                 'exec bwrap --unshare-all --die-with-parent --clearenv --setenv PATH /usr/bin:/bin '
                 '--ro-bind "$root" / --proc /proc --dev /dev --tmpfs /tmp --bind "$2" /tmp/work '
                 '--chdir /tmp/work /usr/local/bin/valec build --no-std --builtins-dir-override '
                 '/Vale/Backend/builtins --clang-override /usr/bin/clang-21 main=src','valen',IMAGE,str(w)]
            proc=subprocess.run(cmd,capture_output=True,text=True,timeout=60)
            if proc.returncode: return {'stage':'compile','diagnostic':(proc.stdout+proc.stderr)[:2000]}
            r=sb(['./build/main'])
        bits=r['stdout'].strip()
        if r['exit'] or not re.fullmatch('[01]{100}',bits): return error('runtime',r)
        matches=[(b=='1')==oracle(t,row) for b,row in zip(bits,ROWS)]
        return {'stage':'executed','public':all(matches[:len(PUBLIC)]),'hidden':all(matches[len(PUBLIC):])}


def trial(row):
    rep,t,a=row
    d=OUT/f'{rep}-{t}-{a}'
    d.mkdir()
    prompt=('Implement the marked expression in '+a+'. Return JSON {"expression":"..."} only. '
            'No I/O, imports, declarations outside the expression, casts bypassing checking or proof escapes. '
            'Epoch and ticket are unsigned integers in 0..255. '+RULES[t]+
            ' Retry is irrelevant to publication. For a tagged state use exhaustive matching or narrowing.\n'+
            fixture(t,a,'EXPRESSION')+'\nPublic (loading,epoch,ticket,retry,expected): '+str([(*r,oracle(t,r)) for r in PUBLIC]))
    for i in (1,2):
        (d/f'prompt-{i}.txt').write_text(prompt)
        try:
            resp=generate(shutil.which('opencode'),MODEL,prompt,180,d/f'transport-{i}.json')
        except RuntimeError as err:
            save(d/f'grade-{i}.json',{'stage':'transport','diagnostic':str(err)}); break
        save(d/f'response-{i}.json',resp)
        try: g=grade(t,a,json.loads(resp['text'])['expression'])
        except (ValueError,TypeError,KeyError): g={'stage':'format'}
        except (TimeoutError,subprocess.TimeoutExpired): g={'stage':'timeout'}
        save(d/f'grade-{i}.json',g)
        if g.get('public'): break
        prompt+='\nPrevious: '+resp['text']+'\nPublic rejection: '+json.dumps({k:v for k,v in g.items() if k!='hidden'})+'\nRepair once.'


def main():
    OUT.mkdir(exist_ok=True)
    schedule=[(r,t,a) for r in range(2) for t in RULES for a in ARMS]
    manifest={'sha256':hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),'schedule':schedule,'model':MODEL}
    if '--trials' in sys.argv:
        assert json.loads((OUT/'freeze.json').read_text())==json.loads(json.dumps(manifest))
        with ThreadPoolExecutor(4) as pool: list(pool.map(trial,schedule))
        return
    for t in RULES:
        with tempfile.TemporaryDirectory() as tmp:
            f=Path(tmp)/'reference.vts'; f.write_text(fixture(t,'proof-web',expression(t,'proof-web')))
            r=subprocess.run([WEB,'baseline',f],env=dict(os.environ,GILT_Z3=str(VERUS/'z3')),capture_output=True,check=True)
            (OUT/(t+'.baseline.json')).write_bytes(r.stdout)
    def control(pair):
        t,a=pair
        controls={k:grade(t,a,expression(t,a,k)) for k in ('reference','type','semantic')}
        if a=='elm':
            controls['omitted-idle']=grade(t,a,'case state of\n    Loading epoch -> True')
        save(OUT/f'controls-{t}-{a}.json',controls)
        g=controls['semantic']
        ok=controls['reference'].get('hidden') and controls['reference'].get('public') and controls['type']['stage']=='compile' and (
            g['stage']=='proof' if a in ('verus','proof-web') else g.get('public') and g.get('hidden') is False)
        if a=='elm': ok=ok and controls['omitted-idle']['stage']=='compile'
        if not ok: print(t,a,str(controls)[:2000],flush=True)
        return ok
    with ThreadPoolExecutor(3) as pool: ok=list(pool.map(control,itertools.product(RULES,ARMS)))
    if not all(ok): raise SystemExit('preflight failed')
    save(OUT/'freeze.json',manifest)


if __name__=='__main__': main()
