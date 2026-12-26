import json
import subprocess
import tempfile
from pathlib import Path

from finance_author import OUT, ROOT, WORK, VERUS, RUST, render, run, save
from ledger_experiment import DRIVER, hidden_traces, oracle


def traces(v):
    inputs, expected = [], []
    for state, requests in hidden_traces():
        line = [*state, len(requests)]
        for req in requests:
            line.extend([*req[:-1], len(req[-1]), *req[-1]])
            state, accepted = oracle(state, req) if req[-1] or not v else (state, False)
            expected.append([*state, accepted])
        inputs.append(" ".join(str(x).lower() for x in line))
    return inputs, expected


def rust(a, v, answer):
    verified = a == "verus"
    base = ROOT / "examples/verus" / ("ledger.rs" if verified else "ledger_rust.rs")
    source = base.read_text().split("pub fn apply_batch")[0]
    transition = render("ledger", a, answer)
    if verified:
        source += transition.split("verus! {")[1].rsplit("}", 1)[0]
    else:
        source += transition
    source += """pub fn apply_batch(s: Ledger, seq: u64, authorized: bool, revoked: bool,
        frozen: bool, amounts: &Vec<u64>, fee: u64) """
    if verified:
        spec = base.read_text().split("fee: u64) -> (r: (Ledger, bool))")[1].split("\n{")[0]
        if v:
            spec = spec.replace("r.1 == allowed", "r.1 == (amounts.len() > 0 && allowed").replace("amounts@, fee),", "amounts@, fee)),")
        source += "-> (r: (Ledger, bool))" + spec
    else:
        source += "-> (Ledger, bool)"
    source += """
    {
        let (fits, amount) = batch_total(amounts, u64::MAX);
        let (ok,sender,recipient,treasury,last_seq) = update(s.sender,s.recipient,s.treasury,
            s.last_seq,seq,authorized,revoked,frozen,fee,fits,amount,amounts.len()==0);
        (Ledger { sender,recipient,treasury,last_seq },ok)
    }
    """
    source += ("}\n" if verified else "") + DRIVER
    commands = ["/verus/rust_verify","--no-cheating","--compile"] if verified else ["/toolchain/bin/rustc","-C","overflow-checks=yes"]
    inputs, expected = traces(v)
    with tempfile.TemporaryDirectory(dir=WORK) as tmp:
        Path(tmp,"driver.rs").write_text(source)
        result = run(tmp, commands+["driver.rs","-o","bin"],RUST,VERUS,timeout=150)
        if result["exit"]:
            raise RuntimeError(result["stderr"][:1800])
        output = run(tmp,["./bin"],RUST,VERUS,stdin="\n".join(inputs)+"\n")
        if output["exit"] or [json.loads(row) for row in output["stdout"].splitlines()] != expected:
            raise RuntimeError(output["stderr"])
        return dict(snapshots=len(expected),traces=len(inputs),compiler=result["stdout"])


def blood(v, answer):
    inputs, expected = traces(v)
    numbers = " ".join(inputs).replace("true","1").replace("false","0").replace(" ",",")
    snapshots = ",".join(str(int(x)) for row in expected for x in row)
    source = render("ledger","blood",answer) + """
test "native replay" {
    let data: [u64] = [DATA]
    let expected: [u64] = [SNAPSHOTS]
    let pos = 0u64
    let n = 0u64
    while pos < data.len() {
        let sender = data[pos]
        let recipient = data[pos+1]
        let treasury = data[pos+2]
        let last = data[pos+3]
        let count = data[pos+4]
        pos += 5
        for _ in 0..count {
            let size = data[pos+5]
            let fits = true
            let amount = 0u64
            for i in 0..size {
                let part = data[pos+6+i]
                if part > 18446744073709551615u64 - amount { fits = false; break }
                amount += part
            }
            if !fits { amount = 0u64 }
            let got = update(sender,recipient,treasury,last,data[pos],data[pos+1]!=0,
                data[pos+2]!=0,data[pos+3]!=0,data[pos+4],fits,amount,size==0)
            sender = got.debit
            recipient = got.credit
            treasury = got.vault
            last = got.recorded
            assert sender == expected[n] && recipient == expected[n+1]
            assert treasury == expected[n+2] && last == expected[n+3]
            assert got.accepted == (expected[n+4] != 0)
            pos += 6 + size
            n += 5
        }
    }
    assert n == expected.len()
}
""".replace("DATA",numbers).replace("SNAPSHOTS",snapshots)
    (WORK/"model/trial.blood").write_text(source)
    result = subprocess.run(["podman","unshare","bash","run"],cwd=WORK,capture_output=True,text=True,timeout=100)
    log = result.stdout + result.stderr
    if result.returncode or "executed=1 passed=1" not in log:
        raise RuntimeError(log[:1200])
    return dict(snapshots=len(expected),traces=len(inputs),compiler=log)


if __name__ == "__main__":
    for arm in ["verus","rust","blood"]:
        for version in [0,1]:
            folder = OUT / f"ledger-{arm}-{version}"
            if (folder/"replay.json").exists():
                continue
            solution = json.loads((folder/"solution.json").read_text())
            result = blood(version,solution) if arm == "blood" else rust(arm,version,solution)
            save(folder/"replay.json",result)
            print(folder.name,result,flush=True)
