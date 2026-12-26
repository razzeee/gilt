import argparse
from concurrent.futures import ThreadPoolExecutor
import hashlib
import itertools
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile
import time

from model_transport import TransportFailure, generate


ROOT = Path(__file__).resolve().parents[1]
OUT = ROOT / "evidence/native-transfer-maintenance"
VERUS = ROOT / "target/aileron-tools/verus-x86-linux"
MODEL = dict(providerID="openai", id="gpt-6.2-astra", variant="medium")
MAX = 2**64 - 1
ARMS = {
    "proof-lang": ROOT / "examples/transfer.proof",
    "verus": ROOT / "examples/verus/transfer.rs",
}
TASKS = {
    "overflow": "Repair the missing recipient capacity check.",
    "refactor": "Refactor the correct admission expression into an if/else that rejects unauthorized or underfunded requests first. On the other branch compare recipient to MAX minus amount.",
}
MUTANT = "authorized && amount <= sender"


def save(path, data):
    with path.open("x") as handle:
        json.dump(data, handle, indent=2)
        handle.write("\n")


def fixture(arm, body=None):
    source = ARMS[arm].read_text()
    start = source.index("\n{\n", source.index("fn can_transfer(")) + 3
    end = source.index("\n}", start)
    if body is None:
        return source[start:end].strip()
    return source[:start] + "    " + body + source[end:]


def maximum(arm):
    return str(MAX) if arm == "proof-lang" else "u64::MAX"


def refactor(arm):
    return f"if !authorized || amount > sender {{ false }} else {{ recipient <= {maximum(arm)} - amount }}"


def prompt(arm, task):
    original = MUTANT if task == "overflow" else fixture(arm)
    return (f"In {arm}, {TASKS[task]} Return only JSON {{\"body\":\"one expression\"}} replacing "
            f"can_transfer's body: `{original}`. Parameters sender, recipient and amount are u64; "
            "authorized is bool. Admit exactly when authorized, funded and credit fits. "
            "On acceptance the caller debits and credits exactly amount; on rejection it leaves both "
            "balances unchanged. Even intermediate arithmetic must fit. Mathematical total is conserved. "
            f"Use {maximum(arm)} for MAX. Use only these names, comparisons, boolean operators, "
            "arithmetic, parentheses, if/else, braces and boolean literals.")


def native_driver():
    cases = itertools.product([0, 1, 7, MAX-1, MAX], repeat=3)
    checks = []
    for (s, r, a), auth in itertools.product(cases, [False, True]):
        pair = (s-a, r+a) if auth and a <= s and r+a <= MAX else (s, r)
        checks.append(f"assert_eq!(transfer({s},{r},{a},{str(auth).lower()}),{pair});")
    return "\nfn main() {\n" + "\n".join(checks) + "\n}"


def grade(arm, body, task):
    words = {"sender", "recipient", "amount", "authorized", "if", "else", "true", "false",
             maximum(arm)}
    tokens = re.findall(r"u64::MAX|\w+|&&|\|\||<=|>=|==|!=|[^\s]", body)
    if len(tokens) > 160 or any(t not in words and t not in {
        "&&", "||", "!", "<", ">", "<=", ">=", "==", "!=", "+", "-", "(", ")", "{", "}"
    } for t in tokens):
        return {"stage": "format"}
    if task == "refactor" and not ("if" in tokens and "else" in tokens and
                                     re.search(r"-\s*\(*\s*amount\b", body)):
        return {"stage": "requested refactor missing"}
    with tempfile.TemporaryDirectory(dir="/tmp/opencode") as tmp:
        path = Path(tmp) / ("transfer" + ARMS[arm].suffix)
        path.write_text(fixture(arm, body) + (native_driver() if arm == "verus" else ""))
        binary = Path(tmp) / "transfer"
        cmd = ([VERUS / "verus", path, "--compile", "-o", binary] if arm == "verus" else
               [ROOT / "target/debug/gilt", "prove", path, "--baseline",
                ROOT / "examples/transfer.contracts.json"])
        proc = subprocess.run(cmd, capture_output=True, text=True, timeout=60, cwd=tmp,
                              env=dict(os.environ, GILT_Z3=str(VERUS / "z3")))
        result = {"stage": "verified" if not proc.returncode else "rejected",
                  "diagnostic": (proc.stdout + proc.stderr).replace(tmp, "<trial>")}
        if not proc.returncode and arm == "verus":
            result["native_pass"] = subprocess.run([binary], cwd=tmp, timeout=10).returncode == 0
        return result


def trial(slot):
    arm, task, rep = slot
    path = OUT / f"{arm}-{task}-{rep}"
    path.mkdir()
    text = prompt(arm, task)
    for i in [1, 2]:
        save(path / f"prompt-{i}.json", text)
        started = time.monotonic()
        try:
            response = generate("opencode", MODEL, text, 180, path / f"usage-{i}.json")
        except TransportFailure as err:
            save(path / f"grade-{i}.json", {"stage": "transport", "error": str(err),
                                            "seconds": time.monotonic()-started})
            return
        save(path / f"response-{i}.json", response)
        try:
            result = grade(arm, json.loads(response["text"])["body"], task)
        except (ValueError, KeyError, TypeError):
            result = {"stage": "format"}
        except subprocess.TimeoutExpired:
            result = {"stage": "timeout"}
        result["seconds"] = time.monotonic()-started
        save(path / f"grade-{i}.json", result)
        if result["stage"] == "verified":
            return
        text += f"\nPrior answer: {response['text']}\nPublic feedback: {result.get('diagnostic', result['stage'])}"


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--trials", action="store_true")
    args = parser.parse_args()
    schedule = list(itertools.product(ARMS, TASKS, range(2)))
    OUT.mkdir(exist_ok=True)
    freeze = {"schedule": schedule, "model": MODEL, "prompts": [prompt(a,t) for a,t,_ in schedule],
              "hashes": {p.name: hashlib.sha256(p.read_bytes()).hexdigest() for p in
                         [Path(__file__), *ARMS.values(), ROOT / "examples/transfer.contracts.json"]}}
    if args.trials:
        assert json.loads((OUT / "freeze.json").read_text()) == json.loads(json.dumps(freeze))
        with ThreadPoolExecutor(max_workers=2) as pool:
            list(pool.map(trial, schedule))
    else:
        for arm in ARMS:
            for name, body in [("reference", fixture(arm)), ("mutant", MUTANT),
                               ("refactor", refactor(arm))]:
                result = grade(arm, body, name)
                print(arm, name, result, flush=True)
                assert result["stage"] == ("rejected" if name == "mutant" else "verified")
                assert result.get("native_pass", True)
                save(OUT / f"control-{arm}-{name}.json", result)
        save(OUT / "freeze.json", freeze)
