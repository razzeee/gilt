import hashlib
import json
import os
import random
import sys
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

import finance_author as f
from ledger_author import LANGUAGES, MODELS, adapter, load

TASK = "escrow"
OUT = f.ROOT / "evidence/escrow-author"
MAX = f.MAX
f.ARGS[TASK] = "cash held paid last expiry owner kind seq now until actor amount authorized revoked frozen finalise"
f.NAMES[TASK] = "accepted available reserved credited recorded deadline holder"
f.FLAGS.extend(["finalise"])
f.RULES[TASK] = """Maintain three expression files for our escrow and permission state machines.
State in order: cash, held, paid, last, expiry, owner. The six outputs after accepted are their replacements.
Old policy only supports opening and exact capture. Old checks are incomplete. Replace all three files.
New rules, over ALL u64 inputs including inconsistent states:
Reject every operation if cash + held mathematically exceeds MAX, or if seq <= last.
Live means held > 0 and now < expiry. Permission means authorized and neither revoked nor frozen.
kind 0 opens or replaces a hold. Requires permission, amount > 0, until > now, and sufficient funds
after refunding the old hold. A live hold can be replaced only by its owner. Expired holds can be
replaced by anyone with permission. Refund and reserve atomically. Install actor and until.
kind 1 captures. Requires permission, a live hold, actor == owner, 0 < amount <= held and room in paid.
Move amount from held to paid. If finalise, refund all remaining held to cash. Otherwise preserve
the remainder in held. Clear expiry and owner to zero exactly when capture leaves no hold.
kind 2 releases the entire positive hold to cash and clears expiry and owner. If live, require authorized
and matching owner, even when frozen or revoked (those flags do NOT block release). After expiration,
release is public. Ignore amount, finalise and until on release.
No other operations allowed. Set last to seq on acceptance. Preserve all fields not explicitly changed.
Time alone never mutates state. No wrapping, saturating or partial updates."""

BASE = "cash <= MAX - held && seq > last"
AUTH = "authorized && !revoked && !frozen"
LIVE = "held > 0 && now < expiry"
OPEN = f"kind == 0 && {AUTH} && amount > 0 && until > now && amount <= cash + held && (!({LIVE}) || actor == owner)"
CAPTURE = f"kind == 1 && {AUTH} && {LIVE} && actor == owner && amount > 0 && amount <= held && amount <= MAX - paid"
RELEASE = "kind == 2 && held > 0 && (now >= expiry || (authorized && actor == owner))"
OLD = {
    "access": "seq > last && authorized && !frozen && ((kind == 0 && held == 0 && amount > 0 && amount <= cash) || (kind == 1 && actor == owner && amount == held && amount <= MAX - paid))",
    "balances": ["if accepted && kind == 0 { cash - amount } else { cash }",
                 "if accepted { if kind == 0 { amount } else { 0 } } else { held }",
                 "if accepted && kind == 1 { paid + amount } else { paid }",
                 "if accepted { seq } else { last }",
                 "if accepted && kind == 0 { until } else { expiry }",
                 "if accepted && kind == 0 { actor } else { owner }"],
    "contracts": ["!accepted || recorded == seq", "accepted || available == cash"],
}
FAULTS = {
    "duplicate": (0, "seq > last", "seq >= last"),
    "stale-owner": (0, "actor == owner", "true"),
    "frozen-open": (0, "!frozen", "true"),
    "open-at-deadline": (0, "until > now", "until >= now"),
    "revoked-capture": (0, "kind == 1 && authorized && !revoked", "kind == 1 && authorized"),
    "expired-capture": (0, "kind == 1 && "+AUTH+" && "+LIVE, "kind == 1 && "+AUTH+" && held > 0 && now <= expiry"),
    "private-expiry": (0, "now >= expiry ||", "now > expiry ||"),
    "release-revoked": (0, "authorized && actor == owner", "authorized && !revoked && actor == owner"),
    "zero-capture": (0, "amount > 0 && amount <= held", "amount <= held"),
    "exact-credit": (0, "amount <= MAX - paid", "amount < MAX - paid"),
    "max-sequence": (0, "seq > last", "seq > last && seq != MAX"),
    "partial-refund": (1, "cash + held - amount", "cash"),
    "lost-change": (1, "if finalise", "if false"),
    "stuck-hold": (2, "held - amount", "held"),
    "lost-credit": (3, "paid + amount", "paid"),
    "consume-rejection": (4, "else { last }", "else { seq }"),
    "stale-deadline": (5, "else { 0 }", "else { expiry }"),
    "stale-holder": (6, "else { 0 }", "else { owner }"),
}


def reference(fault=None):
    body = [
        f"{BASE} && (({OPEN}) || ({CAPTURE}) || ({RELEASE}))",
        "if accepted { if kind == 0 { cash + held - amount } else { if kind == 2 { cash + held } else { if finalise { cash + held - amount } else { cash } } } } else { cash }",
        "if accepted { if kind == 0 { amount } else { if kind == 1 && !finalise { held - amount } else { 0 } } } else { held }",
        "if accepted && kind == 1 { paid + amount } else { paid }",
        "if accepted { seq } else { last }",
    ]
    for new, old in [("until", "expiry"), ("actor", "owner")]:
        body.append("if accepted { if kind == 0 { "+new+" } else { if kind == 1 && !finalise && amount < held { "+old+" } else { 0 } } } else { "+old+" }")
    if fault:
        i, before, after = FAULTS[fault]
        if before not in body[i]:
            raise ValueError(fault)
        body[i] = body[i].replace(before, after, 1)
    return body


def oracle(row):
    cash, held, paid, last, expiry, owner, kind, seq, now, until, actor, amount, auth, revoked, frozen, final = row
    reject = [False, *row[:6]]
    total = cash + held
    if total > MAX or seq <= last:
        return reject
    if kind == 2:
        if held and (expiry <= now or (auth and owner == actor)):
            return [True, total, 0, paid, seq, 0, 0]
        return reject
    if not auth or revoked or frozen or not amount:
        return reject
    if kind == 0 and now < until and amount <= total and (not held or now >= expiry or owner == actor):
        return [True, total-amount, amount, paid, seq, until, actor]
    if kind == 1 and now < expiry and actor == owner and amount <= held and amount + paid <= MAX:
        rest = 0 if final else held-amount
        return [True, total-amount-rest, rest, paid+amount, seq, expiry if rest else 0, owner if rest else 0]
    return reject


def cases():
    base = [5, 6, 8, 2, 7, 3, 0, 4, 5, 9, 3, 4, True, False, False, False]
    edits = [{}, {7:2}, {10:1}, {14:True}, {9:5}, {6:1,13:True}, {6:1,8:7},
             {6:2,8:7,12:False}, {6:2,13:True}, {6:1,11:0}, {6:1,2:MAX-4},
             {7:MAX}, {6:1,15:True}, {6:1}, {6:2}, {6:1,11:6}, {0:MAX}]
    return [[edit.get(i,v) for i,v in enumerate(base)] for edit in edits]


def corpus():
    for row in cases():
        yield row, oracle(row)
    rng = random.Random(913)
    for _ in range(60):
        state = [rng.choice([0,5,MAX-7,MAX]),rng.choice([0,7]),rng.choice([0,MAX-4]),0,4,1]
        for i in range(1,13):
            row = [*state,rng.choice([0,1,1,2,3]),rng.choice([i,i,i-1]),i,i+rng.choice([0,1,4]),
                   rng.choice([1,2]),rng.choice([0,1,4,7,MAX]),rng.randrange(5)!=0,
                   rng.randrange(6)==0,rng.randrange(6)==0,bool(rng.randrange(2))]
            expected = oracle(row)
            yield row, expected
            state = expected[1:]


def prompt(lang):
    text = f.prompt(TASK, lang).replace("debit and credit mean new sender and recipient balances.","")
    return text + "\nOld files: "+json.dumps(OLD)+"""
Instead of body and checks, return the three replacement file keys as in the old files:
access is ONE expression string computing accepted. balances is SIX expression strings for
the remaining outputs, using inputs and accepted only. contracts is 1-12 checks on inputs
and outputs. Flags are authorized, revoked, frozen, finalise and accepted. All other fields
are u64. Protect both directions of acceptance and all fields. Keep cases if required above."""


def assess(arm,x,hidden=False):
    return f.assess(TASK,arm,x,int(hidden),oracle_rows=corpus() if hidden else None)


def audit(arm,x):
    results = {"independent":assess(arm,x,True)}
    for fault in ["reference",*FAULTS]:
        results[fault]=assess(arm,dict(x,body=reference(None if fault=="reference" else fault)))
    return results


def control(lang):
    arm=adapter(lang)
    body=reference()
    checks=[k+" == ("+e+")" for k,e in zip(f.NAMES[TASK].split(),body)]
    path=OUT/f"{lang}-controls.json"
    if not path.exists():
        f.save(path,audit(arm,dict(body=body,checks=checks,cases=cases())))
    for k,g in load(path).items():
        if g["stage"] != ("reject" if k in FAULTS else "pass"):
            raise RuntimeError((lang,k,g))
    print(lang,"controls passed",flush=True)


def trial(model,lang,n):
    arm=adapter(lang)
    d=OUT/f"{model}-{lang}-{n}"
    d.mkdir(exist_ok=True)
    text=prompt(lang)
    for i in (1,2):
        request=d/f"prompt-{i}.json"
        response=d/f"response-{i}.json"
        grade=d/f"grade-{i}.json"
        if not request.exists():
            f.save(request,text)
            try:
                answer=f.generate("opencode",dict(providerID="openai",id=model,variant="medium"),
                                  text,180,d/f"usage-{i}.json",session_root=os.environ["TMPDIR"])
            except f.TransportFailure as error:
                stage="timeout" if error.evidence["error_type"] in ("TimeoutError","TimeoutExpired") else "transport"
                f.save(grade,dict(stage=stage,error=str(error)))
                return
            f.save(response,answer)
        if not response.exists():
            return
        answer=load(response)
        try:
            files=json.loads(answer["text"])
            x=dict(body=[files["access"],*files["balances"]],checks=files["contracts"],cases=files.get("cases"))
            result=load(grade) if grade.exists() else assess(arm,x)
        except (ValueError,TypeError,KeyError):
            result=dict(stage="format")
        if not grade.exists():
            f.save(grade,result)
        print(d.name,i,result["stage"],flush=True)
        if result["stage"]=="pass":
            if not (d/"audit.json").exists():
                f.save(d/"audit.json",audit(arm,x))
            return
        if result["stage"]=="timeout":
            return
        text+="\nPrevious: "+answer["text"]+"\nPublic rejection: "+result.get("log",result["stage"])+"\nRepair once."


def run(lang):
    for row in load(OUT/"freeze.json")["schedule"]:
        if row[1]==lang:
            trial(*row)


if __name__=="__main__":
    OUT.mkdir(exist_ok=True)
    files=[Path(__file__),Path(f.__file__),f.TEMPLATE,Path(__file__).with_name("model_transport.py")]
    config=dict(variant="medium",attempts=2,timeout=180,prompts={l:prompt(l) for l in LANGUAGES},
                schedule=[[m,l,n] for n in range(2) for l in LANGUAGES for m in MODELS[::1 if n==0 else -1]],
                faults=list(FAULTS),hashes={p.name:hashlib.sha256(p.read_bytes()).hexdigest() for p in files})
    with ThreadPoolExecutor(max_workers=4) as pool:
        if sys.argv[1:]==["controls"]:
            list(pool.map(control,LANGUAGES))
            f.save(OUT/"freeze.json",config)
        elif sys.argv[1:]==["trials"] and config==load(OUT/"freeze.json"):
            list(pool.map(run,LANGUAGES))
        else:
            sys.exit("Run controls then trials with the same protocol.")
