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
import time

from calibration_sandbox import run
from model_transport import generate, TransportFailure


ROOT = Path(__file__).resolve().parents[1]
OUT = ROOT / "evidence/search-author"
TEMPLATE = ROOT / "benchmarks/search-author/model.in"
WORK = Path(os.environ["AUTHOR_WORK"])
tempfile.tempdir = str(WORK)
NODE = Path(shutil.which("node")).resolve().parent.parent
VERUS = ROOT / "target/aileron-tools/verus-x86-linux"
RUST = next(Path.home().glob(".rustup/toolchains/1.98.1-*"))
MODEL = dict(providerID="openai", id="gpt-6.2-astra", variant="medium")
ARMS = ["typescript", "blood", "verus", "proof-web"]
FIELDS = ["epoch", "active", "payload"]
ARGS = "epoch active payload kind ticket value retry".split()
FAULTS = ["start-idle", "cancel-live", "idle-success", "stale-success", "stale-close",
          "retry-close", "failure-publish", "ticket-7", "ticket-255", "unknown", "cancel-value", "retry-value"]
SPEC = """Implement a pure search controller transition update(epoch,active,payload,kind,ticket,value,retry).
active and retry are booleans. All other inputs are unsigned bytes. Return (epoch,active,payload).
Kind 0 starts or supersedes: install ticket as epoch and become active. Kind 1 cancels: go idle.
Kind 2 succeeds and kind 3 fails. Ignore either completion unless active with matching ticket.
Matching success publishes value and goes idle. Matching failure stays active only when retry is true.
Ignore other kinds. Retain all fields unless explicitly changed, including the last published payload.
Write both the implementation AND independent protection against future regressions.
Return only JSON. Key body is an array of three expression strings, one per output in order.
Use only inputs, boolean literals, byte literals, == or !=, comparisons, && || !, parentheses and
conditional expressions. No functions, statements, casts, arithmetic, comments or escapes. """
CHANGE = """New requirement: cancel must also clear payload to zero, even when idle.
A matching retryable failure must also clear payload to zero. Preserve every other rule.
Update implementation and protection. Return the complete replacement JSON."""


def prompt(arm):
    text = SPEC
    if arm in ("typescript", "proof-web"):
        text += "Use " + arm + " with === and !== instead of == and !=, and condition ? yes : no. "
    else:
        text += "Use " + arm + " with if condition { yes } else { no }. "
    if arm == "typescript":
        return text + ("Use number literals. Key tests: 1 to 48 test rows, each a JSON array of the seven "
                       "input values followed by three expected output values. Use actual booleans.")
    if arm == "blood":
        text += ("Supply a finite model. Keys kinds, tickets, values: nonempty JSON arrays of up to 8 "
                 "distinct bytes each. The explorer starts at (0,false,0) and applies all combinations "
                 "of those event fields and both retry flags at every reachable state. "
                 "Use unsuffixed numbers. ")
    if arm == "proof-web":
        text += "Use BigInt literals with n suffix. "
    names = "next.epoch, next.active, next.payload" if arm != "verus" else "next.0, next.1, next.2"
    return text + ("Key checks: 1 to 12 boolean expression strings, all must hold after the transition. "
                   "In checks only, refer to output fields as " + names + ".")


def reference(arm, v, fault=""):
    web = arm in ("proof-web", "typescript")
    def n(i):
        return str(i) + ("n" if arm == "proof-web" else "")
    def eq(x, y):
        return f"({x} {'===' if web else '=='} {y})"
    def cond(c, x, y):
        return f"({c} ? {x} : {y})" if web else f"(if {c} {{ {x} }} else {{ {y} }})"
    start, cancel, success, failure = [eq("kind", n(i)) for i in range(4)]
    match = eq("epoch", "ticket")
    ok = f"(active && {match})"
    pub = {"idle-success":match, "stale-success":"active"}.get(fault, ok)
    if fault in ("ticket-7", "ticket-255"):
        pub = f"({ok} && !{eq('ticket', n(fault.split('-')[1]))})"
    close = f"({success} || ({failure} && !retry))"
    if fault == "retry-close":
        close = f"({success} || {failure})"
    closed = f"({ok} && {close})"
    if fault == "stale-close":
        closed = close
    if fault == "unknown":
        closed = f"({closed} || kind > {n(3)})"
    active = cond(start, "false" if fault == "start-idle" else "true",
                  cond(cancel, "active" if fault == "cancel-live" else "false", f"(active && !{closed})"))
    clear = []
    if bool(v) != (fault == "cancel-value"):
        clear.append(cancel)
    if bool(v) != (fault == "retry-value"):
        clear.append(f"({ok} && {failure} && retry)")
    payload = cond(" || ".join(clear), n(0), "payload") if clear else "payload"
    if fault == "failure-publish":
        success = f"({success} || {failure})"
    payload = cond(f"({success} && {pub})", "value", payload)
    return [cond(start, "ticket", "epoch"), active, payload]


def valid(row):
    return isinstance(row, list) and len(row) == 10 and all(
        type(x) is bool if i in (1, 6, 8) else type(x) is int and 0 <= x <= 255 for i, x in enumerate(row))


def validate(a, answer):
    body = answer["body"]
    checks = answer.get("checks", [])
    if not isinstance(body, list) or len(body) != 3 or not isinstance(checks, list):
        raise ValueError("expected three expressions and a list of checks")
    if a == "typescript":
        if not 1 <= len(answer["tests"]) <= 48 or not all(map(valid, answer["tests"])):
            raise ValueError("expected ten typed values per test")
    elif not 1 <= len(checks) <= 12:
        raise ValueError("missing checks")
    if a == "blood":
        for key in ["tickets", "values", "kinds"]:
            xs = answer[key]
            if not isinstance(xs, list) or not 1 <= len(xs) <= 8 or len(set(xs)) != len(xs) or not all(
                    type(i) is int and 0 <= i <= 255 for i in xs):
                raise ValueError("invalid " + key)
    for i, expr in enumerate(body + checks):
        if not isinstance(expr, str) or len(expr) > 2000:
            raise ValueError("invalid expression")
        words = re.findall(r"next\.\w+|\w+|===?|!==?|<=|>=|&&|\|\||[^\s]", expr)
        allowed = set(ARGS + "if else true false && || == != === !== < > <= >= ! ( ) { } ? :".split())
        if i >= 3:
            allowed.update("next." + key for key in (["0","1","2"] if a == "verus" else FIELDS))
        if any(w not in allowed and not re.fullmatch(r"[0-9]+(?:n|u8)?", w) for w in words):
            raise ValueError("unsupported token in " + expr)
        for l, r in [("{","}"),("(",")")]:
            depth = 0
            for c in expr:
                depth += (c == l) - (c == r)
                if depth < 0:
                    raise ValueError("unbalanced expression")
            if depth:
                raise ValueError("unbalanced expression")


def js(a, x):
    ts = a == "typescript"
    def typ(name):
        return "boolean" if name in ("active", "retry") else ("number" if ts else "u8")
    args = ",".join(k + ":" + typ(k) for k in ARGS)
    fields = "".join(k + ":" + typ(k) + ";" for k in FIELDS)
    post = "" if ts else "".join("ensures(" + c.replace("next.", "result.") + ");\n" for c in x["checks"])
    obj = ",".join(k + ":" + e for k,e in zip(FIELDS, x["body"]))
    return f"type State = {{{fields}}};\nexport function update({args}): State {{\n{post}return {{{obj}}};\n}}"


def oracle(row, v):
    e, a, p, k, t, val, retry = row
    if k == 0:
        return [t, True, p]
    if k == 1:
        return [e, False, 0 if v else p]
    if a and e == t:
        if k == 2:
            return [e, False, val]
        if k == 3:
            return [e, retry, 0 if v and retry else p]
    return [e,a,p]


VALUES = [0,1,7,128,255]
ROWS = list(itertools.product(VALUES, [False, True], VALUES, [0,1,2,3,4,255], VALUES, VALUES, [False,True]))


def grade(a, x, v, hidden=False):
    t = time.monotonic()
    def end(stage, log=""):
        return dict(stage=stage, log=log[:1400], seconds=time.monotonic()-t)
    try:
        validate(a, x)
    except (ValueError, KeyError, TypeError) as err:
        return end("format", str(err))
    with tempfile.TemporaryDirectory(dir=WORK) as tmp:
        w = Path(tmp)
        def sb(cmd, node=False, extra=None):
            r = run(w, cmd, NODE if node else RUST, ROOT/"target/frontend-matrix" if node else VERUS, extra)
            return r["exit"], r["stdout"]+r["stderr"]
        if a in ("proof-web", "typescript"):
            node = ["/toolchain/bin/node","--disable-wasm-trap-handler"]
            if a == "proof-web":
                (w/"u.vts").write_text(js(a,x))
                code, log = sb(["env","GILT_Z3=/verus/z3","/proof-eval","baseline","u.vts"], extra=ROOT/"target/debug/gilt-web")
                if code:
                    return end("reject" if '"counterexample": {' in log else "compile", log[log.find('"diagnostics"'):] if '"diagnostics"' in log else log)
                if not hidden:
                    return end("pass")
                (w/"base").write_text(log)
                code, log = sb(["env","GILT_Z3=/verus/z3","/proof-eval","build","u.vts","base","u.mjs"], extra=ROOT/"target/debug/gilt-web")
                if code:
                    return end("build", log)
            else:
                (w/"u.ts").write_text(js(a,x))
                code, log = sb(node+["/verus/node_modules/typescript/bin/tsc","--strict","--target","ES2022","--module","ES2022","--skipLibCheck","u.ts"], True)
                if code:
                    return end("compile",log)
                (w/"u.js").rename(w/"u.mjs")
            rows = [list(r)+oracle(r,v) for r in ROWS] if hidden else x["tests"]
            (w/"drive.mjs").write_text("import {update} from './u.mjs';for(const row of "+json.dumps(rows)+
                "){const r=update(...row.slice(0,7).map(x=>typeof x==='boolean'?x:"+
                ("BigInt(x)" if a=="proof-web" else "x")+
                "));if(Number(r.epoch)!==row[7]||r.active!==row[8]||Number(r.payload)!==row[9]){console.log('mismatch',row,r);process.exit(1)}}")
            code, log = sb(node+["drive.mjs"],True)
            return end("reject" if code and "mismatch" in log else "runtime" if code else "pass",log)
        params = ",".join(k + (": bool" if k in ["active","retry"] else ": u8") for k in ARGS)
        checks = " && ".join("("+c+")" for c in x["checks"])
        if a == "verus":
            src = ("use vstd::prelude::*;\nverus! {\nfn update("+params+
                   ") -> (next: (u8,bool,u8))\n ensures "+checks+",\n{("+",".join(x["body"])+")}\n}\n")
            driver = "fn main() {}"
            if hidden:
                driver = """fn main() {
                for e in [0,1,7,128,255] {for a in [false,true] {for p in [0,1,7,128,255] {
                for k in [0,1,2,3,4,255] {for t in [0,1,7,128,255] {for val in [0,1,7,128,255] {
                for retry in [false,true] {let (epoch,active,payload)=update(e,a,p,k,t,val,retry);
                println!("{} {} {}",epoch,active as u8,payload); }}}}}}}}"""
            (w/"u.rs").write_text(src+driver)
            code, log = sb(["/verus/rust_verify","--no-cheating"]+(["--compile","-o","bin"] if hidden else [])+["u.rs"])
            if code or "1 verified, 0 errors" not in log:
                return end("reject" if "postcondition not satisfied" in log else "compile",log)
            if hidden:
                code, log = sb(["./bin"])
                if code or log.splitlines() != [" ".join(str(int(i)) for i in oracle(r,v)) for r in ROWS]:
                    return end("mismatch")
            return end("pass")
        src = ("namespace verify\n@derive(Copy)\npub struct Output {pub epoch: u8, pub active: bool, pub payload: u8}\n"
               "fn update("+params+") -> Output { Output {"+
               ",".join(k+": "+e for k,e in zip(FIELDS,x["body"]))+"} }\n")
        if hidden:
            src += """test "independent" {
                let xs: [u8] = [0,1,7,128,255]
                let ks: [u8] = [0,1,2,3,4,255]
                let bs: [bool] = [false,true]
                for e in xs { for a in bs { for p in xs { for k in ks { for t in xs { for val in xs { for r in bs {
                    let got = update(e,a,p,k,t,val,r)
                    let hit = a && e == t
                    let change = hit && (k == 2 || k == 3)
                    let clear = V2 && (k == 1 || (hit && k == 3 && r))
                    let expected = if k == 0 {t} else {e}
                    let live = k == 0 || (a && k != 1 && (!change || (k == 3 && r)))
                    let data = if clear {0u8} else {if hit && k == 2 {val} else {p}}
                    assert got.epoch == expected && got.active == live && got.payload == data
                }}}}}}}
            }""".replace("V2",str(bool(v)).lower())
        else:
            model = TEMPLATE.read_text()
            for key in ("kinds","tickets","values"):
                model = model.replace(key.upper(),json.dumps(x[key]))
            src += "fn invariant("+params+", next: Output) -> bool { "+checks+" }\n"+model
        (WORK/"model/trial.blood").write_text(src)
        proc = subprocess.run(["podman","unshare","bash","run"],cwd=WORK,capture_output=True,text=True,timeout=60)
        log = proc.stdout+proc.stderr
        if proc.returncode or "executed=1 passed=1" not in log:
            return end("reject" if "assert failed" in log else "compile",log)
        return end("pass",log)


def control(a, v):
    body = reference(a,v)
    if a == "typescript":
        rows = [next(r for r in ROWS if triggers(f,r,v)) for f in FAULTS]
        return dict(body=body, tests=[list(r)+oracle(r,v) for r in rows])
    keys = ["0","1","2"] if a == "verus" else FIELDS
    eq = " === " if a == "proof-web" else " == "
    return dict(body=body, checks=["next."+k+eq+e for k,e in zip(keys,body)],
                kinds=[0,1,2,3,4], tickets=VALUES, values=[0,1])


def triggers(f,r,v):
    e,a,p,k,t,val,retry = r
    hit = a and e == t
    return {"start-idle":k == 0,"cancel-live":k == 1 and a,
            "idle-success":not a and e == t and k == 2 and val != p,
            "stale-success":a and e != t and k == 2 and val != p,
            "stale-close":a and e != t and k == 2,
            "retry-close":hit and k == 3 and retry,
            "failure-publish":hit and k == 3 and not retry and val != p,
            "ticket-7":hit and t == 7 and k == 2 and val != p,
            "ticket-255":hit and t == 255 and k == 2 and val != p,
            "unknown":a and k > 3,"cancel-value":k == 1 and p != 0,
            "retry-value":hit and k == 3 and retry and p != 0}[f]


def save(path, data):
    with path.open("x") as f:
        json.dump(data,f,indent=2)
        f.write("\n")


def check(a,x,v,hidden=False):
    try:
        return grade(a,x,v,hidden)
    except (TimeoutError, subprocess.TimeoutExpired):
        return {"stage":"timeout"}


def trial(a, v, previous):
    d = OUT/f"{a}-{v}"
    d.mkdir()
    text = prompt(a)
    if v:
        text += "\nPrevious solution: "+json.dumps(previous)+"\n"+CHANGE
    for i in [1,2]:
        save(d/f"prompt-{i}.json",text)
        start = time.monotonic()
        try:
            response = generate("opencode",MODEL,text,180,d/f"usage-{i}.json")
        except TransportFailure as e:
            save(d/f"grade-{i}.json",dict(stage="transport",error=str(e),elapsed=time.monotonic()-start))
            return None
        save(d/f"response-{i}.json",response)
        try:
            x = json.loads(response["text"])
            g = check(a,x,v)
        except (ValueError,TypeError):
            g = {"stage":"invalid JSON"}
        g["elapsed"] = time.monotonic()-start
        save(d/f"grade-{i}.json",g)
        print(a,v,i,g["stage"],flush=True)
        if g["stage"]=="pass":
            save(d/"solution.json",x)
            return x
        text += "\nPrior proposal: "+response["text"]+"\nPublic rejection: "+json.dumps(g)+"\nRepair once."


def main():
    OUT.mkdir(exist_ok=True)
    freeze = dict(model=MODEL,arms=ARMS,prompts=[prompt(a) for a in ARMS],change=CHANGE,
                  faults=FAULTS,hashes={p.name:hashlib.sha256(p.read_bytes()).hexdigest()
                  for p in (Path(__file__),TEMPLATE)})
    if sys.argv[1]=="controls":
        for a,v in itertools.product(ARMS,range(2)):
            path = OUT/f"control-{a}-{v}.json"
            x = control(a,v)
            results = {"correct":check(a,x,v),"execution":check(a,x,v,True)}
            for f in FAULTS:
                results[f]=check(a,dict(x,body=reference(a,v,f)),v)
            print(a,v,{k:g["stage"] for k,g in results.items()},flush=True)
            if any(g["stage"] != ("reject" if k in FAULTS else "pass") for k,g in results.items()):
                raise RuntimeError(results)
            save(path,results)
        save(OUT/"freeze.json",freeze)
        return
    if json.loads((OUT/"freeze.json").read_text())!=freeze:
        raise RuntimeError("changed protocol")
    if sys.argv[1]=="trials":
        for a in ARMS:
            x=trial(a,0,None)
            if x:
                trial(a,1,x)
    elif sys.argv[1]=="audit":
        for path in sorted(OUT.glob("*/solution.json")):
            a,vs=path.parent.name.rsplit("-",1)
            v=int(vs)
            x=json.loads(path.read_text())
            results={"execution":check(a,x,v,True),"correct":check(a,dict(x,body=reference(a,v)),v)}
            for f in FAULTS:
                results[f]=check(a,dict(x,body=reference(a,v,f)),v)
            save(path.parent/"audit.json",results)
            print(a,v,{k:g["stage"] for k,g in results.items()},flush=True)


if __name__=="__main__":
    main()
