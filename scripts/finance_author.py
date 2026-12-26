import hashlib
import itertools
import os
import json
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import time

from ledger_experiment import hidden_traces, oracle, MAX
from search_author import ROOT, WORK, VERUS, RUST, MODEL, generate, TransportFailure, run, save


OUT = ROOT / "evidence/finance-author"
TEMPLATE = ROOT / "benchmarks/search-author/finance.in"
TASKS = {"transfer":["rust","blood","verus","proof-lang"], "ledger":["rust","blood","verus"]}
ARGS = {"transfer":"sender recipient amount authorized",
        "ledger":"sender recipient treasury last seq authorized revoked frozen fee fits amount empty"}
FLAGS = "authorized revoked frozen fits empty accepted".split()
NAMES = {"transfer":"accepted debit credit", "ledger":"accepted debit credit vault recorded"}
RULES = {
    "transfer":"Accept exactly when authorized, funded and credit fits. On acceptance debit sender and credit recipient by amount.",
    "ledger":"""A supplied checked fold of a variable length batch gives fits (sum fits u64), amount
(sum if fits, else 0), empty (batch length zero). Accept exactly when authorized, not revoked, not frozen,
seq > last, fits, sender covers amount plus one fee, recipient can receive amount and treasury can receive fee.
An empty batch is eligible. On acceptance sender pays amount plus fee, recipient receives amount,
treasury receives fee, last becomes seq. vault and recorded are the new treasury and last."""
}
CHANGES = {"transfer":"Also reject amount zero.", "ledger":"Also reject empty batches even if funded. A nonempty batch of zeros is still eligible."}
FAULTS = ["unauthorized","exact-funds","ticket-7","maximum","no-debit","no-credit","partial-rejection","zero"]
EXTRA = ["revoked","frozen","replay","sum-overflow","no-fee","no-record"]


def prompt(t,a):
    text = f"""In {a} implement a financial transition, and independently specify it. Return JSON only.
Inputs in order: {ARGS[t]}. All quantities and sequence numbers are u64. Flags are bool.
{RULES[t]} Every rejection preserves every state field. Avoid all intermediate overflow and underflow.
Outputs in order: {NAMES[t]}. accepted is bool. debit and credit mean new sender and recipient balances.
Key body: array of expression strings, one per output. The first is bound as accepted for later expressions.
Key checks: 1 to 12 independent boolean expressions (strings) on the inputs and named outputs that must all
hold. Protect the full decision and all updates. Use only inputs, permitted outputs, true false, unsuffixed
integer literals, MAX (u64 maximum constant provided), + - comparisons == != < > <= >= && || ! parentheses
and if condition {{ expr }} else {{ expr }}. No declarations, calls, casts or comments. Guard all arithmetic
in checks too; express conservation via exact field changes without summing balances."""
    if a in ["rust","blood"]:
        text += """ Also provide key cases: 1 to 24 concrete input rows, each a JSON array in the stated input
order with integer values and booleans. You may write "MAX" as a quoted value. The runner """
        text += ("model checks your invariant across these actions." if a=="blood" else "tests your checks on these cases.")
    return text


def reference(t,v,f=""):
    ledger=t=="ledger"
    parts=["authorized","amount <= MAX - recipient"]
    if ledger:
        parts += ["!revoked","!frozen","seq > last","fits","fee <= MAX - treasury","fee <= sender",
                  "amount <= sender - fee"]
    else:
        parts.append("amount <= sender")
    if f=="unauthorized":
        parts.remove("authorized")
    if f in ("revoked","frozen","sum-overflow"):
        parts.remove({"revoked":"!revoked","frozen":"!frozen","sum-overflow":"fits"}[f])
    if f=="replay":
        parts[4]="seq >= last"
    if f=="exact-funds":
        parts[-1]=parts[-1].replace("<=","<")
    if f=="ticket-7":
        parts.append("amount != 7")
    if f=="maximum":
        parts.append("sender != MAX")
    if bool(v)!=(f=="zero"):
        parts.append("!empty" if ledger else "amount != 0")
    amount="sender - amount"+(" - fee" if ledger else "")
    body=[" && ".join(parts), "sender" if f=="no-debit" else "if accepted { "+amount+" } else { sender }",
          "recipient" if f=="no-credit" else "if accepted { recipient + amount } else { "+
          ("0" if f=="partial-rejection" else "recipient")+" }"]
    if ledger:
        body += ["treasury" if f=="no-fee" else "if accepted { treasury + fee } else { treasury }",
                 "last" if f=="no-record" else "if accepted { seq } else { last }"]
    return body


def corpus(t,v):
    if t=="transfer":
        for s,r,n,auth in itertools.product([0,1,7,MAX-1,MAX],[0,1,7,MAX-1,MAX],[0,1,7,MAX-1,MAX],[False,True]):
            ok=auth and n<=s and r+n<=MAX and (not v or n!=0)
            yield [s,r,n,auth],[ok,s-n if ok else s,r+n if ok else r]
    else:
        for state,requests in hidden_traces():
            for req in requests:
                amounts=req[-1]
                total=sum(amounts)
                row=[*state,*req[:-1],total<=MAX,total if total<=MAX else 0,not amounts]
                state,ok=oracle(state,req) if amounts or not v else (state,False)
                yield row,[ok,*state]


def validate(t,a,x):
    args=ARGS[t].split()
    names=NAMES[t].split()
    if len(x["body"])!=len(names) or not 1<=len(x["checks"])<=12:
        raise ValueError("wrong expression count")
    for i,e in enumerate(x["body"]+x["checks"]):
        ids=args+([] if not i else ["accepted"] if i<len(names) else names)
        if not isinstance(e,str) or len(e)>2000 or any(w not in ids+"MAX true false if else ( ) { } + - == != < > <= >= && || !".split()
            and not w.isdecimal() for w in re.findall(r"\w+|==|!=|<=|>=|&&|\|\||[^\s]",e)):
            raise ValueError("unsupported expression")
        for l,r in [("(",")"),("{","}")]:
            depth=0
            for c in e:
                depth+=(c==l)-(c==r)
                if depth<0:
                    raise ValueError("scope")
            if depth:
                raise ValueError("scope")
    cases=[]
    if a in ("rust","blood"):
        if not 1<=len(x["cases"])<=24:
            raise ValueError("case count")
        for row in x["cases"]:
            row=[MAX if value=="MAX" else value for value in row]
            if len(row)!=len(args) or not all(type(val) is bool if key in FLAGS else type(val) is int and 0<=val<=MAX
                                             for key,val in zip(args,row)):
                raise ValueError("case type or length")
            if t=="ledger" and ((row[-1] and (not row[-3] or row[-2])) or (not row[-3] and row[-2])):
                raise ValueError("impossible batch summary")
            cases.append(row)
    return cases


def subst(text,mapping):
    return re.sub(r"\b\w+\b",lambda m:mapping.get(m[0],m[0]),text)


def render(t,a,x):
    args=ARGS[t].split()
    names=NAMES[t].split()
    typed=lambda keys:", ".join(k+": "+("bool" if k in FLAGS else "u64") for k in keys)
    params=typed(args)
    body=[e.replace("MAX",str(MAX) if a=="proof-lang" else str(MAX)+"u64" if a=="blood" else "u64::MAX") for e in x["body"]]
    checks=" && ".join("("+e+")" for e in x["checks"])
    checks=checks.replace("MAX",str(MAX) if a=="proof-lang" else str(MAX)+"u64" if a=="blood" else "u64::MAX")
    if a=="proof-lang":
        calls={k:k+"("+", ".join(args)+")" for k in names}
        src=""
        for i,k in enumerate(names):
            e=subst(body[i],calls)
            src+=f"fn {k}({params}) -> "+("bool" if not i else "u64")+" { "+e+" }\n"
        return src+f"fn laws({params}) -> bool ensures result; "+"{ "+subst(checks,calls)+" }\n"
    if a=="blood":
        fields=lambda keys:", ".join("pub "+typed([k]) for k in keys)
        src="namespace verify\n@derive(Copy)\npub struct Input { "+fields(args)+" }\n"
        src+="@derive(Copy)\npub struct Output { "+fields(names)+" }\n"
        src+="fn update("+params+") -> Output {\nlet accepted = "+body[0]+"\nOutput { accepted: accepted, "
        src+=", ".join(k+": "+e for k,e in zip(names[1:],body[1:]))+" }\n}\n"
        src+="fn valid(row: Input) -> bool {\nlet got = update("+", ".join("row."+k for k in args)+")\n"
        return src+subst(checks,{k:("row." if k in args else "got.")+k for k in args+names})+"\n}\n"
    typ="(bool"+", u64"*(len(names)-1)+")"
    implementation="{let accepted = "+body[0]+";\n(accepted,"+",".join(body[1:])+")}\n"
    if a=="verus":
        refs={k:"out."+str(i) for i,k in enumerate(names)}
        refs.update({k:"("+refs.get(k,k)+" as int)" for k in args+names if k not in FLAGS})
        post=subst(checks.replace("u64::MAX","(u64::MAX as int)"),refs)
        return "use vstd::prelude::*;\nverus! {\nfn update("+params+") -> (out: "+typ+")\nensures "+post+",\n"+implementation+"}\n"
    return ("fn update("+params+") -> "+typ+implementation+"fn valid("+params+") -> bool {\nlet ("+
            ",".join(names)+")=update("+",".join(args)+");\n"+checks+"\n}\n")


def grade(t,a,x,hidden=False,*,oracle_rows=None):
    try:
        rows=validate(t,a,x)
    except (ValueError,TypeError,KeyError) as e:
        return dict(stage="format",log=str(e))
    if hidden:
        rows,expected=zip(*(corpus(t,hidden-1) if oracle_rows is None else oracle_rows))
        if a=="proof-lang" and t=="transfer":
            x=dict(x,checks=control(t,a,hidden-1)["checks"])
    src=render(t,a,x)
    flat=lambda row:",".join(str(i).lower() for i in row)
    if a=="blood":
        record=lambda name,fields,r:name+" {"+",".join(k+": "+str(i).lower() for k,i in zip(fields.split(),r))+"}"
        literals=[record("Input",ARGS[t],r) for r in rows]
        if hidden:
            pairs=list(dict.fromkeys(zip(literals,[record("Output",NAMES[t],r) for r in expected])))
            src+='test "hidden" {\n'
            src+='let inputs: [Input] = ['+",\n".join(p[0] for p in pairs)+']\n'
            src+='let outputs: [Output] = ['+",\n".join(p[1] for p in pairs)+']\n'
            src+="for i in 0..inputs.len() {\nlet row = inputs[i]\nlet got = update("+",".join("row."+k for k in ARGS[t].split())+")\n"
            src+="assert "+" && ".join("got."+k+" == outputs[i]."+k for k in NAMES[t].split())+"\n}\n}\n"
        else:
            src+=TEMPLATE.read_text().replace("COUNT",str(len(rows))).replace("ROWS",",\n".join(literals))
        (WORK/"model/trial.blood").write_text(src)
        p=subprocess.run(["podman","unshare","bash","run"],cwd=WORK,capture_output=True,text=True,timeout=90)
        log=p.stdout+p.stderr
        ok=p.returncode==0 and "executed=1 passed=1" in log
        return dict(stage="pass" if ok else "reject" if "assert failed" in log else "compile",log=log[:1200])
    with tempfile.TemporaryDirectory(dir=WORK) as tmp:
        w=Path(tmp)
        if a=="proof-lang":
            sample=hidden and t!="transfer"
            if sample:
                for i,(row,want) in enumerate(zip(rows,expected)):
                    predicates=[f"({key}({flat(row)}) == {flat([value])})"
                                for key,value in zip(NAMES[t].split(),want)]
                    src+=f"test row_{i} {{ "+ " && ".join(predicates)+" }\n"
            (w/"u.proof").write_text(src)
            r=run(w,["env","GILT_Z3=/verus/z3","/proof-eval","samples" if sample else "prove","u.proof"],RUST,VERUS,os.getenv("AUTHOR_GILT",ROOT/"target/debug/gilt"))
        else:
            cmd=["/verus/rust_verify","--no-cheating"] if a=="verus" else ["/toolchain/bin/rustc","-C","overflow-checks=yes"]
            if a=="verus" and hidden:
                cmd+=["--compile"]
            src+="fn main(){\n"
            if hidden or a=="rust":
                src+="for ("+ARGS[t].replace(" ",",")+",want) in [\n"
                src+=",\n".join("("+flat(r)+","+("("+flat(expected[i])+")" if hidden else "true")+")" for i,r in enumerate(rows))
                src+="] {assert_eq!("+("update" if hidden else "valid")+"("+ARGS[t].replace(" ",",")+"),want);}\n"
            (w/"u.rs").write_text(src+"}")
            r=run(w,cmd+["u.rs","-o","bin"],RUST,VERUS)
            if not r["exit"] and (a=="rust" or hidden):
                r=run(w,["./bin"],RUST,VERUS)
        log=r["stdout"]+r["stderr"]
        rejected=any(word in log for word in ["postcondition not satisfied","replayed counterexample","counterexample: {","panicked at","might underflow","might overflow"])
        return dict(stage="pass" if not r["exit"] else "reject" if rejected else "compile",log=log[:1300])


def control(t,a,v):
    body=reference(t,v)
    names=NAMES[t].split()
    checks=[k+" == ("+e+")" for k,e in zip(names,body)]
    cases=[[10,5,7,True],[10,5,7,False],[10,5,10,True],[10,5,0,True],[MAX,0,1,True]]
    if t=="ledger":
        base=[10,5,0,1,2,True,False,False,1,True,7,False]
        cases=[base]
        for edits in [{5:False},{6:True},{7:True},{4:1},{9:False,10:0},{0:8},{0:MAX},{10:0,11:True}]:
            cases.append([edits.get(i,val) for i,val in enumerate(base)])
    return dict(body=body,checks=checks,cases=cases)


def assess(t,a,x,hidden=0,*,oracle_rows=None):
    start=time.monotonic()
    try:
        result=grade(t,a,x,hidden,oracle_rows=oracle_rows)
    except (TimeoutError,subprocess.TimeoutExpired):
        result={"stage":"timeout"}
    return dict(result,seconds=time.monotonic()-start)


def audit(t,a,v,x):
    results={"independent":assess(t,a,x,v+1)}
    for f in ["reference"]+FAULTS+(EXTRA if t=="ledger" else []):
        results[f]=assess(t,a,dict(x,body=reference(t,v,f)))
    print(t,a,v,{k:g["stage"] for k,g in results.items()},flush=True)
    return results


def trial(t,a,v,old):
    d=OUT/f"{t}-{a}-{v}"
    d.mkdir()
    text=prompt(t,a)
    if v:
        text+="\nPrevious solution: "+json.dumps(old)+"\nRequirement change: "+CHANGES[t]+" Update implementation and protection. Return complete JSON."
    for i in [1,2]:
        save(d/f"prompt-{i}.json",text)
        start=time.monotonic()
        try:
            answer=generate("opencode",MODEL,text,180,d/f"usage-{i}.json")
        except TransportFailure as e:
            save(d/f"grade-{i}.json",dict(stage="transport",error=str(e),elapsed=time.monotonic()-start))
            return None
        save(d/f"response-{i}.json",answer)
        try:
            x=json.loads(answer["text"])
            g=assess(t,a,x)
        except (ValueError,TypeError):
            g={"stage":"invalid JSON"}
        g["elapsed"]=time.monotonic()-start
        save(d/f"grade-{i}.json",g)
        print(d.name,i,g["stage"],flush=True)
        if g["stage"]=="pass":
            save(d/"solution.json",x)
            return x
        text+="\nPrevious: "+answer["text"]+"\nPublic rejection: "+json.dumps(g)+"\nRepair once."


def main(mode):
    OUT.mkdir(exist_ok=True)
    schedule=[(t,a) for t in TASKS for a in TASKS[t]]
    freeze=dict(model=MODEL,prompts=[prompt(t,a) for t,a in schedule],changes=CHANGES,
                faults=FAULTS,additional_ledger=EXTRA,hashes={p.name:hashlib.sha256(p.read_bytes()).hexdigest()
                for p in (Path(__file__),TEMPLATE,ROOT/"scripts/ledger_experiment.py")})
    if mode=="controls":
        for t,a in schedule:
            for v in [0,1]:
                path=OUT/f"control-{t}-{a}-{v}.json"
                if path.exists():
                    continue
                results=audit(t,a,v,control(t,a,v))
                if any(g["stage"]!=("pass" if k in ["independent","reference"] else "reject") for k,g in results.items()):
                    raise RuntimeError({k:g for k,g in results.items() if g["stage"]!="reject"})
                save(path,results)
        save(OUT/"freeze.json",freeze)
        return
    if freeze!=json.loads((OUT/"freeze.json").read_text()):
        raise RuntimeError("changed protocol")
    for t,a in schedule:
        old=None
        for v in [0,1]:
            d=OUT/f"{t}-{a}-{v}"
            if mode=="trials" and not d.exists():
                trial(t,a,v,old)
            if not (d/"solution.json").exists():
                break
            old=json.loads((d/"solution.json").read_text())
            if mode=="audit" and not (d/"audit.json").exists():
                save(d/"audit.json",audit(t,a,v,old))


if __name__=="__main__":
    main(sys.argv[1])
