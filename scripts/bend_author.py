import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import time

from search_author import ARGS, CHANGE, FAULTS, MODEL, ROOT, ROWS, SPEC, WORK, generate, oracle, save, TransportFailure


OUT = ROOT / "evidence/bend-author"
FIX = ROOT / "benchmarks/bend"
FIELDS = ["epoch_out", "active_out", "payload_out"]
TYPES = ["U32", "Bool", "U32"]
PROMPT = SPEC.split("Use only inputs")[0] + """
Use Bend 2.0.41. Unsigned bytes are passed as U32. Define for all U32, including unknown kinds.
In addition to body, supply key laws: array of three expected-output expressions specifying each
field for every input. These become protected equality laws against the corresponding function.
Key proofs: three Bend proof terms as strings. Each must prove the corresponding equality.
The runner supplies imports, reusable binders, signatures, and proof headers. Use only input names,
decimal U32 literals, True{}, False{}, U32.is_eq(x, y), U32.is_ne(x, y), U32.is_gt(x, y),
Bool.and(a, b), Bool.or(a, b), Bool.not(a), Bool.pick(U32, condition, yes, no) or
Bool.pick(Bool, condition, yes, no). No other calls, comments or declarations.
The available proof term {==} proves equality by definitional reduction when the sides compute
to the same term. A failed check permits one repair. Specify the intended behavior, not a few examples."""


def pick(typ, cond, yes, no):
    return f"Bool.pick({typ}, {cond}, {yes}, {no})"


def reference(v):
    start = "U32.is_eq(kind, 0)"
    cancel = "U32.is_eq(kind, 1)"
    hit = "Bool.and(active, U32.is_eq(ticket, epoch))"
    success = f"Bool.and({hit}, U32.is_eq(kind, 2))"
    fail = f"Bool.and({hit}, U32.is_eq(kind, 3))"
    close = f"Bool.or({cancel}, Bool.or({success}, Bool.and({fail}, Bool.not(retry))))"
    clear = f"Bool.or({cancel}, Bool.and({fail}, retry))"
    return [pick("U32",start,"ticket","epoch"),
            pick("Bool",start,"True{}",f"Bool.and(active, Bool.not({close}))"),
            pick("U32",success,"value",pick("U32",clear,"0","payload") if v else "payload")]


def mutate(body, v, fault):
    changed = list(body)
    if fault == "equivalent":
        changed[0] = pick("U32","U32.is_ne(kind, 0)","epoch","ticket")
        return changed
    eq = "U32.is_eq(ticket, epoch)"
    hit = f"Bool.and(active, {eq})"
    rules = {
        "start-idle":(1,0,"True{}","False{}"),
        "cancel-live":(1,1,"True{}","active"),
        "idle-success":(2,2,eq,"value"),
        "stale-success":(2,2,"active","value"),
        "stale-close":(1,2,"True{}","False{}"),
        "retry-close":(1,3,hit,"False{}"),
        "failure-publish":(2,3,hit,"value"),
        "ticket-7":(2,2,"U32.is_eq(ticket, 7)","payload"),
        "ticket-255":(2,2,"U32.is_eq(ticket, 255)","payload"),
        "unknown":(1,None,"U32.is_gt(kind, 3)","False{}"),
        "cancel-value":(2,1,"True{}","payload" if v else "0"),
        "retry-value":(2,3,f"Bool.and({hit}, retry)","payload" if v else "0"),
    }
    idx,k,c,val = rules[fault]
    if k is not None:
        c = f"Bool.and(U32.is_eq(kind, {k}), {c})"
    changed[idx] = pick(TYPES[idx],c,val,body[idx])
    return changed


def sources(x):
    args = ", ".join(ARGS)
    params = ["+"+k+": "+("Bool" if k in ["active","retry"] else "U32") for k in ARGS]
    code = "import Base\n"
    laws = "import Base\nimport ./Policy.bend as P\n"
    proofs = "import Base\nimport ./LAWS.bend as Laws\n"
    for key in ["body","laws","proofs"]:
        if not isinstance(x[key],list) or len(x[key])!=3:
            raise ValueError("expected three "+key+" strings")
        for expr in x[key]:
            if not isinstance(expr,str) or len(expr)>2500:
                raise ValueError("invalid expression")
            if key=="proofs":
                if expr.strip()!="{==}":
                    raise ValueError("restricted to definitional equality")
            elif not re.fullmatch(r"(?:[ (),]|[0-9]+|True\{\}|False\{\}|U32(?:\.is_(?:eq|ne|gt))?|Bool(?:\.(?:and|or|not|pick))?|epoch|active|payload|kind|ticket|value|retry)+",expr):
                raise ValueError("outside the allowed expression language: "+expr)
    for i,(name,typ) in enumerate(zip(FIELDS,TYPES)):
        code+=f"\ndef {name}({', '.join(params)}) -> {typ}:\n  {x['body'][i]}\n"
        laws+=f"\nlaw {name}:\n"+"".join("  for "+p+"\n" for p in params)
        laws+="  {P."+name+"("+args+") == "+x["laws"][i]+" : "+typ+"}\n"
        proofs+=f"\ndef Laws.{name}({args}):\n  {x['proofs'][i]}\n"
    return {"Policy.bend":code,"LAWS.bend":laws,"PROOF.bend":proofs}


def cmd(*args):
    return subprocess.run(args,cwd=WORK,timeout=90,capture_output=True,text=True,
                          env=dict(os.environ,HOME=os.environ["HOME"] if args[0]=="podman" else str(WORK),TMPDIR=str(WORK)))


def check(x):
    try:
        for name,text in sources(x).items():
            (WORK/name).write_text(text)
        p=cmd("bend/bin/bend","PROOF.bend","--verdict")
        log=(p.stdout+p.stderr).replace(str(WORK),"<work>")
        return dict(stage="pass" if p.returncode==0 and "ALL PROOFS CHECK" in log else "reject",log=log[:1400])
    except (TypeError,KeyError,ValueError) as e:
        return dict(stage="format",log=str(e))


def execute(v, native_check=True):
    expected=[oracle(r,v) for r in ROWS]
    (WORK/"drive.mjs").write_text("""import p from './policy.mjs';
const rows="""+json.dumps(ROWS)+""";
console.log(JSON.stringify(rows.map(r=>[p.epoch_out(...r),p.active_out(...r),p.payload_out(...r)])));
""")
    cmd("bend/bin/bend","Policy.bend","-o","policy.mjs").check_returncode()
    js=cmd("node","drive.mjs")
    js.check_returncode()
    got=json.loads(js.stdout)
    if not native_check:
        if len(got)!=len(expected):
            raise RuntimeError("incomplete JavaScript output")
        return sum(x!=y for x,y in zip(got,expected))
    build=cmd("podman","unshare","bash",str(FIX/"native"))
    if build.returncode:
        raise RuntimeError(build.stderr[:1200])
    native=cmd("./prog")
    native.check_returncode()
    values=json.loads(native.stdout)
    return dict(js=got==expected,native=values==[e*512+a*256+p for e,a,p in expected],
                rows=len(expected),first=got[:2],native_rows=len(values))


def audit(x,v):
    results={"original":check(x)}
    for f in FAULTS+["equivalent"]:
        results[f]=check(dict(x,body=mutate(x["body"],v,f)))
        results[f]["js_mismatches"]=execute(v,False)
        if (f=="equivalent") != (results[f]["js_mismatches"]==0):
            raise RuntimeError(f)
        if results[f]["stage"]=="reject" and "SOME PROOFS FAIL" not in results[f]["log"]:
            raise RuntimeError(results[f])
    check(x)
    results["execution"]=execute(v)
    return results


def main():
    OUT.mkdir(exist_ok=True)
    shutil.copy(FIX/"Run.bend",WORK/"Run.bend")
    frozen=dict(model=MODEL,prompt=PROMPT,revision=CHANGE,faults=FAULTS,hashes={
        p.name:hashlib.sha256(p.read_bytes()).hexdigest() for p in
        [Path(__file__),ROOT/"scripts/search_author.py",FIX/"Run.bend",FIX/"native",WORK/"bend/bin/bend"]})
    if sys.argv[1]=="controls":
        for v in [0,1]:
            x=dict(body=reference(v),laws=reference(v),proofs=["{==}"]*3)
            g=audit(x,v)
            print(v,{k:r.get("stage",r) for k,r in g.items()},flush=True)
            if g["original"]["stage"]!="pass" or not all(g["execution"][k] for k in ["js","native"]) or any(g[f]["stage"]!="reject" for f in FAULTS):
                raise RuntimeError(g["original"])
            save(OUT/f"control-{v}.json",g)
        save(OUT/"freeze.json",frozen)
        return
    if frozen!=json.loads((OUT/"freeze.json").read_text()):
        raise RuntimeError("changed protocol")
    text=PROMPT
    for v in [0,1]:
        d=OUT/str(v)
        d.mkdir()
        for i in [1,2]:
            save(d/f"prompt-{i}.json",text)
            t=time.monotonic()
            try:
                ans=generate("opencode",MODEL,text,180,d/f"usage-{i}.json")
            except TransportFailure as e:
                save(d/f"grade-{i}.json",dict(stage="transport",log=str(e)))
                return
            save(d/f"response-{i}.json",ans)
            try:
                x=json.loads(ans["text"])
                grade=check(x)
            except ValueError:
                grade=dict(stage="format",log="invalid JSON")
            save(d/f"grade-{i}.json",dict(grade,elapsed=time.monotonic()-t))
            print(v,i,grade,flush=True)
            if grade["stage"]=="pass":
                break
            text+="\nPrevious: "+ans["text"]+"\nPublic rejection: "+json.dumps(grade)+"\nRepair once."
        else:
            return
        for name,src in sources(x).items():
            (d/name).write_text(src)
        save(d/"audit.json",audit(x,v))
        text=PROMPT+"\nPrevious solution: "+json.dumps(x)+"\n"+CHANGE


if __name__=="__main__":
    main()
