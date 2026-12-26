import hashlib
import itertools
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import time

from model_transport import generate, TransportFailure


ROOT = Path(__file__).resolve().parents[1]
FIX = ROOT / "benchmarks/blood-trials"
BASE = ROOT / "benchmarks/blood"
OUT = ROOT / "evidence/blood-maintenance"
WORK = Path(os.environ["BLOOD_WORK"]).resolve()
MODEL = dict(providerID="openai", id="gpt-6.2-astra", variant="medium")
MAX = "18446744073709551615u64"
GOOD = {"publish": "active && epoch == ticket", "pending": "active && (epoch != ticket || retry)",
        "admit": f"authorized && amount <= sender && amount <= {MAX} - recipient"}
BUG = "authorized && amount <= sender"
REFACTOR = f"if !authorized || amount > sender {{ false }} else {{ recipient <= {MAX} - amount }}"
TASKS = ["publish", "pending", "overflow", "refactor"]


def save(path, data):
    with path.open("x") as f:
        json.dump(data, f, indent=2)
        f.write("\n")


def prompt(task):
    if task in ("publish", "pending"):
        sample = ROOT / f"evidence/frontend-search-matrix/0-{task}-mojo/prompt-1.txt"
        lines = sample.read_text().splitlines()
        return (lines[0].replace("in mojo", "in Blood") +
                "\nfn decide(active: bool, epoch: u8, ticket: u8, retry: bool) -> bool { EXPRESSION }\n" +
                lines[-1])
    sample = ROOT / f"evidence/native-transfer-maintenance/verus-{task}-0/prompt-1.json"
    return json.loads(sample.read_text()).replace("In verus,", "In Blood,").replace("u64::MAX", MAX)


def build(folder, *args):
    if (WORK / "run").exists():
        return subprocess.run(["podman", "unshare", "bash", "run", folder, *args], cwd=WORK,
                              text=True, capture_output=True, timeout=90)
    return subprocess.run(["blood", *args], cwd=WORK / folder, text=True, capture_output=True,
                          timeout=90, env=dict(os.environ, BLOOD_NO_VERDICT_CACHE="1"))


def grade(task, expr, arm):
    tokens = re.findall(r"\w+|&&|\|\||<=|>=|==|!=|[^\s]", expr)
    allowed = set("active epoch ticket retry authorized sender recipient amount true false if else && || ! < > <= >= == != ( ) { } + -".split())
    if not tokens or len(tokens) > 160 or set(tokens) - allowed - {MAX, "7", "7u8"}:
        return {"stage": "format"}
    if task == "refactor" and not ("if" in tokens and "else" in tokens and
                                   re.search(r"-\s*\(*\s*amount\b", expr)):
        return {"stage": "refactor missing"}
    functions = (FIX / "functions.in").read_text()
    for key, value in GOOD.items():
        functions = functions.replace(key.upper(), expr if key == (task if task in GOOD else "admit") else value)
    result = {}
    if arm == "model":
        (WORK / "model/trial.blood").write_text((FIX / "model.blood").read_text() + "\n" + functions)
        start = time.monotonic()
        proc = build("model", "test")
        result["model_seconds"] = time.monotonic() - start
        log = proc.stdout + proc.stderr
        result["model_log"] = log[:1600]
        if proc.returncode or "executed=1 passed=1" not in log:
            return dict(result, stage="model" if "failed=1" in log else "model build")
    (WORK / "bench/main.blood").write_text("namespace policies\n" + functions + "\n" +
                                          (FIX / "exports.in").read_text())
    for target, args in [("native", ["-o", "native.so"]),
                         ("wasm", ["--target", "wasm32-unknown", "-o", "policies.wasm"])]:
        proc = build("bench", "build", "policies", "--emit", "cdylib", *args)
        if proc.returncode:
            return dict(result, stage=target + " build", diagnostic=(proc.stdout + proc.stderr)[:1200])
    if task in ("publish", "pending"):
        public = subprocess.run([sys.executable, FIX / "public.py", WORK / "bench/native.so", task],
                                capture_output=True, text=True, timeout=10)
        if public.returncode:
            return dict(result, stage="public mismatch", case=public.stdout)
    proc = subprocess.run([sys.executable, BASE / "check.py", WORK / "bench"], capture_output=True,
                          text=True, timeout=30)
    return dict(result, stage="passed" if not proc.returncode else "execution",
                execution=(proc.stdout + proc.stderr)[:1200])


def trial(rep, task, arm):
    folder = OUT / f"{rep}-{task}-{arm}"
    folder.mkdir()
    text = prompt(task)
    for i in [1, 2]:
        save(folder / f"prompt-{i}.json", text)
        start = time.monotonic()
        try:
            answer = generate("opencode", MODEL, text, 180, folder / f"usage-{i}.json")
        except TransportFailure as e:
            save(folder / f"grade-{i}.json", dict(stage="transport", error=str(e), seconds=time.monotonic()-start))
            return
        save(folder / f"response-{i}.json", answer)
        try:
            expr = json.loads(answer["text"])["expression" if task in GOOD else "body"]
            result = grade(task, expr, arm)
        except (ValueError, KeyError, TypeError):
            result = {"stage": "format"}
        except subprocess.TimeoutExpired:
            result = {"stage": "timeout"}
        result["seconds"] = time.monotonic() - start
        save(folder / f"grade-{i}.json", result)
        print(folder.name, i, result["stage"], flush=True)
        if result["stage"] in ("passed", "execution"):
            return
        text += "\nPrevious: " + answer["text"] + "\nPublic rejection: " + json.dumps(result) + "\nRepair once."


def main():
    OUT.mkdir(exist_ok=True)
    shutil.copy(BASE / "package.blood", WORK / "bench/package.blood")
    (WORK / "model/package.blood").write_text('Package { name: "verify", version: "0.1.0" }')
    schedule = [[r, task, arm] for r in range(2) for j, task in enumerate(TASKS)
                for arm in (["plain", "model"] if (r+j)%2 == 0 else ["model", "plain"])]
    files = [Path(__file__), *(p for p in FIX.glob("*") if p.is_file()), BASE / "check.py", BASE / "check.mjs", BASE / "package.blood"]
    freeze = dict(model=MODEL, schedule=schedule, prompts={t: prompt(t) for t in TASKS},
                  hashes={p.name: hashlib.sha256(p.read_bytes()).hexdigest() for p in files})
    if "--trials" in sys.argv:
        if json.loads((OUT / "freeze.json").read_text()) != freeze:
            raise RuntimeError("changed protocol")
        for slot in schedule:
            trial(*slot)
        return
    for arm, task in itertools.product(["plain", "model"], TASKS):
        body = {"refactor": REFACTOR, "overflow": GOOD["admit"]}.get(task, GOOD.get(task))
        if task != "refactor":
            body = BUG if task == "overflow" else f"({body}) && ticket != 7"
        result = grade(task, body, arm)
        print(task, arm, result, flush=True)
        expected = "passed" if task == "refactor" else ("model" if arm == "model" else "execution")
        if result["stage"] != expected:
            raise RuntimeError("bad control")
        save(OUT / f"control-{task}-{arm}.json", result)
    save(OUT / "freeze.json", freeze)


if __name__ == "__main__":
    main()
