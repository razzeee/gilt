#!/usr/bin/env python3
"""Application-kernel traces and measured Rust/Verus repair/refactor trials."""
import argparse
import hashlib
import json
from pathlib import Path
import random
import re
import subprocess
import tempfile
import time
from calibration import checked_body
from calibration_sandbox import run as sandbox, probe
from model_transport import generate, sum_usage

MAX = (1 << 64) - 1
TASKS = [
    {"id": "revocation", "target": "apply_batch", "kind": "repair", "request": "Repair revocation handling: revocation must override authorization without changing any ledger field."},
    {"id": "batch-budget", "target": "batch_total", "kind": "repair", "request": "Repair aggregate batch admission. Every amount fitting individually is insufficient; the whole mathematical sum must fit, without overflow or partial application."},
    {"id": "fee-routing", "target": "apply_batch", "kind": "repair", "request": "Repair fee routing and preserve conservation. The recipient receives only batch amounts; the treasury receives exactly one fee per accepted batch."},
    {"id": "reverse-fold", "target": "batch_total", "kind": "refactor", "request": "Refactor the correct accumulator to iterate from the last vector element down to the first using a decreasing index. Preserve all contracts and observable results, including failure behavior."},
]
REQUIREMENTS = "State has sender, recipient, treasury and last_seq. Accept exactly when authorized, not revoked, not frozen, seq > last_seq, and funds/capacity cover the mathematical sum of amounts plus a once-per-batch fee. An empty batch may charge its fee and consume its sequence. Every rejection preserves all four fields. Old/duplicate sequence numbers never reapply. Preserve the total sender+recipient+treasury. Handle full u64 range and variable-length vectors without overflow. This is in-memory state; no durability or authentication claim."


def sha(text):
    return hashlib.sha256(text.encode()).hexdigest()


def body_of(source, target):
    start = source.index(f"// BEGIN {target}\n") + len(f"// BEGIN {target}\n")
    end = source.index(f"    // END {target}", start)
    return source[start:end].strip()


def replace_body(source, target, body):
    if target not in ("batch_total", "apply_batch"):
        raise ValueError("unapproved edit surface")
    checked_body(body, "verus")
    start = source.index(f"// BEGIN {target}\n") + len(f"// BEGIN {target}\n")
    end = source.index(f"    // END {target}", start)
    return source[:start] + "    " + body.strip() + "\n" + source[end:]


def merge_chunks(base, chunks):
    seen = set()
    merged = base
    for chunk in chunks:
        if chunk["base_sha256"] != sha(base):
            raise ValueError("stale chunk")
        if chunk["target"] in seen:
            raise ValueError("conflicting function bodies")
        if sha(chunk["body"]) != chunk["body_sha256"]:
            raise ValueError("tampered body")
        seen.add(chunk["target"])
        merged = replace_body(merged, chunk["target"], chunk["body"])
    return merged


def mutated(base, task):
    body = body_of(base, task["target"])
    if task["id"] == "revocation":
        body = body.replace(" || revoked", "", 1)
    elif task["id"] == "batch-budget":
        body = body.replace("amount > limit - acc", "amount > limit", 1)
    elif task["id"] == "fee-routing":
        body = body.replace("recipient: s.recipient + amount", "recipient: s.recipient + amount + fee", 1)
    return replace_body(base, task["target"], body)


def oracle(state, request):
    sender, recipient, treasury, last = state
    seq, auth, revoked, frozen, fee, amounts = request
    amount = sum(amounts)
    accepted = auth and not revoked and not frozen and seq > last and amount + fee <= sender and recipient + amount <= MAX and treasury + fee <= MAX
    next_state = [sender-amount-fee, recipient+amount, treasury+fee, seq] if accepted else list(state)
    assert sum(next_state[:3]) == sum(state[:3])
    return next_state, accepted


PUBLIC = [([100, 20, 0, 0], [(1, True, False, False, 0, [10, 20]), (1, True, False, False, 0, [10, 20]), (2, False, False, False, 0, [1])])]


def hidden_traces():
    cases = []
    for state in [[100, 20, 0, 0], [MAX, 0, 0, 0], [MAX, MAX, 0, 0], [MAX, 0, MAX, 0], [0, 0, 0, 0], [100, 20, 0, MAX]]:
        cases.append((state, [(1, True, False, False, 3, [10, 20]), (2, True, True, False, 0, [1]), (3, True, False, True, 0, [1]), (4, True, False, False, 0, [60, 60]), (5, True, False, False, 0, [MAX, MAX]), (6, True, False, False, 1, []), (6, True, False, False, 1, []), (MAX, True, False, False, 0, [])]))
    rng = random.Random(20261017)
    for _ in range(100):
        state = [rng.choice([1000, MAX]), rng.choice([0, 20, MAX-3]), rng.choice([0, MAX-3]), 0]
        requests = []
        for i in range(1, 17):
            requests.append((rng.choice([i, i-1, MAX]) if rng.randrange(6)==0 else i, rng.randrange(5)!=0, rng.randrange(10)==0, rng.randrange(10)==0, rng.choice([0,1,3,MAX]) if rng.randrange(5)==0 else 1, [rng.choice([0,1,30,MAX]) for _ in range(rng.randrange(6))]))
        cases.append((state, requests))
    return cases


DRIVER = r'''
fn main() {
    use std::io::BufRead;
    for line in std::io::stdin().lock().lines() {
        let line = line.unwrap();
        let mut p = line.split_whitespace();
        let mut s = Ledger { sender: p.next().unwrap().parse().unwrap(), recipient: p.next().unwrap().parse().unwrap(), treasury: p.next().unwrap().parse().unwrap(), last_seq: p.next().unwrap().parse().unwrap() };
        let count: usize = p.next().unwrap().parse().unwrap();
        for _ in 0..count {
            let seq = p.next().unwrap().parse().unwrap();
            let auth = p.next().unwrap().parse().unwrap();
            let revoked = p.next().unwrap().parse().unwrap();
            let frozen = p.next().unwrap().parse().unwrap();
            let fee = p.next().unwrap().parse().unwrap();
            let n: usize = p.next().unwrap().parse().unwrap();
            let amounts: Vec<u64> = (0..n).map(|_| p.next().unwrap().parse().unwrap()).collect();
            let (next, applied) = apply_batch(s, seq, auth, revoked, frozen, &amounts, fee);
            println!("[{},{},{},{},{}]", next.sender, next.recipient, next.treasury, next.last_seq, applied);
            s = next;
        }
    }
}
'''


def encode(traces):
    lines, expected = [], []
    for initial, requests in traces:
        tokens = list(map(str, initial)) + [str(len(requests))]
        state = list(initial)
        for seq, auth, revoked, frozen, fee, amounts in requests:
            tokens += [str(seq), str(auth).lower(), str(revoked).lower(), str(frozen).lower(), str(fee), str(len(amounts))] + list(map(str,amounts))
            state, accepted = oracle(state, (seq,auth,revoked,frozen,fee,amounts))
            expected.append(state + [accepted])
        lines.append(" ".join(tokens))
    return "\n".join(lines)+"\n", expected


def evaluate(args, arm, code, traces, out):
    start = time.monotonic()
    out.mkdir(parents=True, exist_ok=False)
    (out / "source.rs").write_text(code)
    with tempfile.TemporaryDirectory(prefix="ledger-", dir="/tmp/opencode") as directory:
        work = Path(directory)
        assert code.count("fn main() {}") == 1
        (work / "candidate.rs").write_text(code.replace("fn main() {}", DRIVER))
        command = ["/toolchain/bin/rustc", "--edition=2021", "-C", "overflow-checks=yes", "/work/candidate.rs", "-o", "/work/program"] if arm == "rust" else ["/verus/rust_verify", "--compile", "--edition=2021", "/work/candidate.rs", "-o", "/work/program"]
        built = sandbox(work, command, args.toolchain, args.verus)
        (out / "build.json").write_text(json.dumps(built,indent=2))
        if built["exit"]:
            return {"accepted": False, "proof": False if arm=="verus" else None, "diagnostics": (built["stdout"]+built["stderr"])[-16000:], "elapsed_ms": (time.monotonic()-start)*1000}
        if arm == "verus" and not re.search(r"verification results:: \d+ verified, 0 errors",built["stdout"]+built["stderr"]):
            raise RuntimeError("missing verifier success marker")
        stdin, expected = encode(traces)
        ran = sandbox(work,["/work/program"],args.toolchain,args.verus,stdin=stdin,timeout=10)
        (out / "execution.json").write_text(json.dumps(ran,indent=2))
    try:
        actual = [json.loads(line) for line in ran["stdout"].splitlines()]
    except ValueError:
        actual = []
    passed = ran["exit"]==0 and json.dumps(actual)==json.dumps(expected)
    mismatch = next((i for i,(a,b) in enumerate(zip(actual,expected)) if json.dumps(a)!=json.dumps(b)), min(len(actual),len(expected)))
    return {"accepted": passed, "proof": True if arm=="verus" else None, "snapshots": len(expected), "diagnostics": [] if passed else {"snapshot": mismatch, "expected": expected[mismatch] if mismatch<len(expected) else None, "actual": actual[mismatch] if mismatch<len(actual) else None, "exit": ran["exit"]}, "elapsed_ms": (time.monotonic()-start)*1000}


def reverse_body(verus):
    invariant = "invariant i <= amounts.len(), acc <= limit, acc as int + sum_prefix(amounts@, i as int) == sum_prefix(amounts@, amounts@.len() as int), decreases i," if verus else ""
    proof = "proof { sum_monotone(amounts@, 0, i as int - 1); }" if verus else ""
    return f"let mut i = amounts.len(); let mut acc: u64 = 0; while i > 0 {invariant} {{ let amount = amounts[i - 1]; if amount > limit - acc {{ {proof} return (false, 0); }} acc = acc + amount; i = i - 1; }} (true, acc)"


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--out",type=Path,required=True)
    parser.add_argument("--verus",type=Path,required=True)
    parser.add_argument("--toolchain",type=Path,required=True)
    parser.add_argument("--trials",action="store_true")
    parser.add_argument("--resume",action="store_true")
    parser.add_argument("--opencode",default="/home/razze/.opencode/bin/opencode")
    args=parser.parse_args()
    if args.resume:
        manifest=json.loads((args.out/"manifest.json").read_text())
        for path,expected in manifest["files"].items():
            checked=args.out/"runner-before-resume.py" if path=="scripts/ledger_experiment.py" else Path(path)
            if hashlib.sha256(checked.read_bytes()).hexdigest()!=expected:
                raise RuntimeError(f"frozen input changed: {path}")
        bases={arm:Path("examples/verus/ledger"+("_rust" if arm=="rust" else "")+".rs").read_text() for arm in ("rust","verus")}
        assert {arm:sha(base) for arm,base in bases.items()}==manifest["base_sha256"]
        assert (args.out/"preflight.json").exists()
        (args.out/"resume.json").write_text(json.dumps({"reason":"server restart cancelled runner after first saved trial; completed trials reused", "runner_sha256":hashlib.sha256(Path(__file__).read_bytes()).hexdigest()},indent=2))
        trials(args,bases)
        return
    args.out.mkdir(parents=True,exist_ok=False)
    (args.out/"sandbox.json").write_text(json.dumps(probe(args.toolchain,args.verus),indent=2))
    bases={arm:Path("examples/verus/ledger"+("_rust" if arm=="rust" else "")+".rs").read_text() for arm in ("rust","verus")}
    (args.out/"manifest.json").write_text(json.dumps({"tasks":TASKS,"requirements":REQUIREMENTS,"base_sha256":{arm:sha(base) for arm,base in bases.items()},"files":{path:hashlib.sha256(Path(path).read_bytes()).hexdigest() for path in ["scripts/ledger_experiment.py","scripts/calibration.py","scripts/calibration_sandbox.py","scripts/model_transport.py","benchmarks/ledger/PROTOCOL.md"]},"limits":{"repetitions":2,"proposals":5,"request_seconds":120,"trial_seconds":600}},indent=2))
    (args.out/"hidden-traces.json").write_text(json.dumps(hidden_traces(),indent=2))
    records=[]
    for arm,base in bases.items():
        reference=evaluate(args,arm,base,hidden_traces(),args.out/f"reference-{arm}")
        assert reference["accepted"],reference
        reverse=replace_body(base,"batch_total",reverse_body(arm=="verus"))
        result=evaluate(args,arm,reverse,hidden_traces(),args.out/f"reverse-{arm}")
        assert result["accepted"],result
        records.append({"arm":arm,"reference":reference,"reverse":result})
        chunks=[]
        for target,body in [("batch_total",reverse_body(arm=="verus")),("apply_batch",body_of(base,"apply_batch").replace("!authorized || revoked || frozen", "frozen || revoked || !authorized",1))]:
            chunks.append({"base_sha256":sha(base),"target":target,"body":body,"body_sha256":sha(body)})
        merged=merge_chunks(base,chunks)
        assert merged==merge_chunks(base,list(reversed(chunks)))
        composition=evaluate(args,arm,merged,hidden_traces(),args.out/f"composition-{arm}")
        assert composition["accepted"],composition
        for bad in [[chunks[0],chunks[0]],[dict(chunks[0],base_sha256="stale")],[dict(chunks[0],body="0")]]:
            try:
                merge_chunks(base,bad)
            except ValueError:
                pass
            else:
                raise AssertionError("invalid chunk accepted")
        (args.out/f"chunks-{arm}.json").write_text(json.dumps(chunks,indent=2))
        records.append({"arm":arm,"composition":composition,"reverse_order_identical":True,"stale_conflicting_tampered_rejected":True})
        for task in TASKS[:3]:
            result=evaluate(args,arm,mutated(base,task),hidden_traces(),args.out/f"seed-{task['id']}-{arm}")
            assert not result["accepted"],(arm,task)
            records.append({"arm":arm,"seed":task["id"],"result":result})
    (args.out/"preflight.json").write_text(json.dumps(records,indent=2))
    print("references, reverse refactors and seeded-defect rejection passed",flush=True)
    if args.trials:
        trials(args,bases)


def trials(args,bases):
    model={"providerID":"openai","id":"gpt-6-astra","variant":"medium"}
    records=[]
    for repetition in range(2):
        for index,task in enumerate(TASKS):
            arms=["rust","verus"] if (repetition+index)%2==0 else ["verus","rust"]
            for arm in arms:
                directory=args.out/f"trial-{repetition}-{task['id']}-{arm}"
                if args.resume and (directory/"trial.json").exists():
                    saved=json.loads((directory/"trial.json").read_text())
                    assert saved["task"]==task["id"] and saved["arm"]==arm and saved["repetition"]==repetition
                    records.append(saved)
                    print("retained completed trial",directory.name,flush=True)
                    continue
                directory.mkdir()
                base=mutated(bases[arm],task)
                code=base
                attempts=[]
                history=[]
                record={"task":task["id"],"arm":arm,"repetition":repetition,"attempts":attempts}
                start=time.monotonic()
                try:
                    feedback=evaluate(args,arm,code,PUBLIC,directory/"initial")
                    for attempt in range(5):
                        remaining=600-(time.monotonic()-start)
                        if remaining<=0:
                            raise TimeoutError("trial deadline")
                        prompt=json.dumps({"instruction":"Return exactly JSON with one body string replacing only the named implementation. No tools, declarations, comments, attributes, string literals, unsafe or proof bypasses. Preserve all signatures/contracts/helpers. Rust uses executable code only. Verus may use checked proof blocks, reveal, assertions and loop invariants; sum_monotone is available. Iteration over Vec uses len() and indexed access. u64 arithmetic is checked. A passing example run does not discharge the requested repair/refactor.","arm":arm,"requirements":REQUIREMENTS,"change":task["request"],"target":task["target"],"source":code,"public_traces":PUBLIC,"feedback":{k:feedback[k] for k in ("accepted","diagnostics")},"history":history,"attempt":attempt+1,"maximum_attempts":5})
                        (directory/f"attempt-{attempt}.prompt.json").write_text(prompt)
                        model_start=time.monotonic()
                        response=generate(args.opencode,model,prompt,min(120,remaining),
                                          evidence_path=directory/f"attempt-{attempt}.transport.json")
                        model_ms=(time.monotonic()-model_start)*1000
                        (directory/f"attempt-{attempt}.response.json").write_text(json.dumps(response,indent=2))
                        try:
                            proposal=json.loads(response["text"])
                            if not isinstance(proposal,dict) or set(proposal)!={"body"}:
                                raise ValueError("expected only body")
                            code=replace_body(base,task["target"],proposal["body"])
                        except (ValueError,TypeError) as error:
                            feedback={"accepted":False,"diagnostics":str(error)}
                        else:
                            feedback=evaluate(args,arm,code,PUBLIC,directory/f"attempt-{attempt}")
                        attempts.append({"usage":response["usage"],"prompt_sha256":sha(prompt),"response_sha256":sha(response["text"]),"model_ms":model_ms,"feedback":feedback})
                        history.append({"response":response["text"],"feedback":{k:feedback[k] for k in ("accepted","diagnostics")}})
                        if feedback["accepted"]:
                            break
                    hidden=evaluate(args,arm,code,hidden_traces(),directory/"hidden")
                    record.update(status="completed",hidden=hidden,visible_success=feedback["accepted"],changed=sha(code)!=sha(base),usage=sum_usage(attempts),usage_complete=True,elapsed_ms=(time.monotonic()-start)*1000)
                except (RuntimeError,TimeoutError,subprocess.TimeoutExpired) as error:
                    captured=[json.loads(path.read_text()) for path in directory.glob('attempt-*.transport.json')]
                    known=sum_usage([{'usage': item['known_usage']} for item in captured])
                    record.update(status="infrastructure-blocked",error=str(error),usage=None,
                                  known_usage=known,usage_complete=False)
                (directory/"trial.json").write_text(json.dumps(record,indent=2))
                records.append(record)
                (args.out/"progress.json").write_text(json.dumps(records,indent=2))
                print(task["id"],arm,repetition,record["status"],"attempts",len(attempts),"hidden",record.get("hidden",{}).get("accepted"),flush=True)
    totals=[]
    for arm in ("rust","verus"):
        selected=[r for r in records if r["arm"]==arm]
        complete=all(r.get('usage_complete',r['status']=='completed') for r in selected)
        known=sum_usage([{'usage':r.get('known_usage',r['usage'])} for r in selected])
        totals.append({"arm":arm,"trials":len(selected),"completed":sum(r["status"]=="completed" for r in selected),"hidden_successes":sum(r.get("hidden",{}).get("accepted",False) for r in selected),"attempts":sum(len(r["attempts"]) for r in selected),"usage":known if complete else None,"known_usage":known,"usage_complete":complete})
    (args.out/"summary.json").write_text(json.dumps({"model":model,"totals":totals,"trials":records,"scope":"in-memory ledger kernel; reverse-refactor completion additionally requires structural audit"},indent=2))
    print(json.dumps(totals,indent=2))


if __name__=="__main__":
    main()
