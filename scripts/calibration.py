#!/usr/bin/env python3
"""Matched Rust / Verus / proof-lang calibration; host-only references and oracle."""
import argparse
import hashlib
import itertools
import json
from pathlib import Path
import random
import re
import subprocess
import tempfile
import time
from calibration_tasks import TASKS, MAX, FITS_SPEC, source, oracle
from calibration_sandbox import run as sandbox, probe
from model_transport import generate, sum_usage


def digest(text):
    return hashlib.sha256(text.encode()).hexdigest()


def checked_body(body, arm):
    if not isinstance(body, str) or not body.strip() or len(body) > 24000 or not body.isascii():
        raise ValueError("body must be a nonempty ASCII string of at most 24000 characters")
    if any(token in body for token in ('//', '/*', '*/', '#', '"', "'")):
        raise ValueError("comments, attributes and string/character literals are outside the proposal surface")
    if re.search(r"\b(fn|mod|use|extern|unsafe|assume|admit|assume_specification|external_body|external|axiom)\b", body):
        raise ValueError("declarations, unsafe code and proof escape hatches are forbidden")
    stack = []
    for char in body:
        if char in "({[":
            stack.append(char)
        elif char in ")}]":
            if not stack or stack.pop() != {')': '(', '}': '{', ']': '['}[char]:
                raise ValueError("body escapes expression boundary")
    if stack:
        raise ValueError("unbalanced delimiters")
    return body


def driver(task):
    parts = []
    for name, ty in task["params"]:
        if ty == "&Vec<u64>":
            parts.append(f"let n: usize = parts.next().unwrap().parse().unwrap(); let {name}: Vec<u64> = (0..n).map(|_| parts.next().unwrap().parse().unwrap()).collect();")
        else:
            parts.append(f"let {name}: {ty} = parts.next().unwrap().parse().unwrap();")
    arguments = ",".join(("&" if ty == "&Vec<u64>" else "") + name for name, ty in task["params"])
    output = 'println!("[{},{}]", value.0, value.1);' if task["returns"] == "(u64, u64)" else 'println!("{}", value);'
    return '\nfn main() { use std::io::BufRead; for line in std::io::stdin().lock().lines() { let line=line.unwrap(); let mut parts=line.split_whitespace(); ' + " ".join(parts) + f" let value=candidate({arguments}); " + output + " } }\n"


def inputs(cases):
    def encode(value):
        if isinstance(value, list):
            return str(len(value)) + " " + " ".join(map(str, value))
        if isinstance(value, bool):
            return str(value).lower()
        return str(value)
    return "".join(" ".join(encode(value) for value in case) + "\n" for case in cases)


def hidden_cases(task):
    rng = random.Random(20261016 + TASKS.index(task))
    boundaries = [0, 1, 2, 999, 1000, 1001, (1 << 32) - 1, 1 << 63, MAX - 1, MAX]
    cases = list(task["examples"])
    for _ in range(500):
        row = []
        for _, ty in task["params"]:
            if ty == "bool":
                row.append(bool(rng.randrange(2)))
            elif ty == "&Vec<u64>":
                row.append([rng.choice(boundaries) if rng.randrange(2) else rng.randrange(MAX + 1) for _ in range(rng.randrange(17))])
            else:
                row.append(rng.choice(boundaries) if rng.randrange(2) else rng.randrange(MAX + 1))
        if task["id"] == "midpoint":
            row[:2] = sorted(row[:2])
        if task["id"] == "fee-composition":
            row[1] = min(row[0], row[1])
        cases.append(tuple(row))
    if task["id"] in ("midpoint", "rounded-fee"):
        cases += [(a,b) for a,b in itertools.product(boundaries, repeat=2) if task["id"] != "midpoint" or a <= b]
    if task["id"] == "revocation":
        cases += [(MAX, 1, *bits) for bits in itertools.product((False, True), repeat=4)]
    if task["id"] == "retry-receipt":
        cases += [(MAX, last, seq, amount, auth) for last, seq, amount, auth in itertools.product([0, 1, MAX], [0, 1, MAX], [0, 1, MAX], [False, True])]
    if task["id"] == "batch-admission":
        cases += [([MAX, 1], MAX), ([MAX, MAX], MAX), ([0] * 128, 0), ([1] * 128, 127), ([1] * 128, 128)]
    return cases


def evaluate(args, task, arm, body, cases, directory):
    start = time.monotonic()
    code = source(task, arm, body)
    directory.mkdir(parents=True, exist_ok=False)
    suffix = "proof" if arm == "proof" else "rs"
    (directory / f"candidate.{suffix}").write_text(code)
    verification = None
    with tempfile.TemporaryDirectory(prefix="calibration-", dir="/tmp/opencode") as work:
        work = Path(work)
        (work / f"candidate.{suffix}").write_text(code + (driver(task) if arm != "proof" else ""))
        if arm == "proof":
            result = subprocess.run([str(args.proof), "prove", str(work / "candidate.proof"), "--modular", "--json"], capture_output=True, text=True, timeout=40)
            verification = json.loads(result.stdout)
            (directory / "verification.json").write_text(json.dumps(verification, indent=2))
            if any(d["code"] in ("solver", "proof-inconclusive") for d in verification["diagnostics"]):
                raise RuntimeError("proof infrastructure/inconclusive failure")
            if verification["status"] != "passed":
                return {"accepted": False, "verification_passed": False, "diagnostics": verification["diagnostics"], "elapsed_ms": (time.monotonic()-start)*1000}
        else:
            command = ["/toolchain/bin/rustc", "--edition=2021", "-C", "overflow-checks=yes", "/work/candidate.rs", "-o", "/work/program"]
            if arm == "verus":
                command = ["/verus/rust_verify", "--compile", "--edition=2021", "/work/candidate.rs", "-o", "/work/program"]
            built = sandbox(work, command, args.toolchain, args.verus)
            (directory / "build.json").write_text(json.dumps(built, indent=2))
            if built["exit"] != 0:
                return {"accepted": False, "verification_passed": False if arm == "verus" else None, "diagnostics": [{"code": "compile-or-proof", "message": (built["stdout"] + built["stderr"])[-12000:]}], "elapsed_ms": (time.monotonic()-start)*1000}
            if arm == "verus" and not re.search(r"verification results:: \d+ verified, 0 errors", built["stdout"] + built["stderr"]):
                raise RuntimeError("missing Verus verification success marker")
        command = ["/proof-eval", "/work/candidate.proof"] if arm == "proof" else ["/work/program"]
        ran = sandbox(work, command, args.toolchain, args.verus, args.proof_eval if arm == "proof" else None, inputs(cases), 10)
        (directory / "execution.json").write_text(json.dumps(ran, indent=2))
    expected = [oracle(task, case) for case in cases]
    try:
        actual = [json.loads(line) for line in ran["stdout"].splitlines()]
    except ValueError:
        actual = []
    passed = ran["exit"] == 0 and actual == expected
    diagnostics = []
    if not passed:
        mismatch = next((i for i,(a,b) in enumerate(zip(actual,expected)) if a != b), min(len(actual),len(expected)))
        diagnostics = [{"code": "behavior", "message": "execution did not match expected behavior", "case": cases[mismatch] if mismatch < len(cases) else None, "expected": expected[mismatch] if mismatch < len(cases) else None, "actual": actual[mismatch] if mismatch < len(actual) else None, "exit": ran["exit"]}]
    return {"accepted": passed, "verification_passed": True if arm != "rust" else None, "diagnostics": diagnostics, "cases": len(cases), "elapsed_ms": (time.monotonic()-start)*1000}


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--verus", type=Path, required=True)
    parser.add_argument("--toolchain", type=Path, required=True)
    parser.add_argument("--proof", type=Path, default=Path("target/release/gilt"))
    parser.add_argument("--proof-eval", type=Path, default=Path("target/release/examples/calibration_eval"))
    parser.add_argument("--trials", action="store_true")
    parser.add_argument("--opencode", default="/home/razze/.opencode/bin/opencode")
    args = parser.parse_args()
    args.proof = args.proof.resolve()
    args.out.mkdir(parents=True, exist_ok=False)
    prepared_at = time.monotonic()
    isolation = probe(args.toolchain, args.verus)
    (args.out / "sandbox.json").write_text(json.dumps(isolation, indent=2))
    public = [{"id": t["id"], "kind": t["kind"], "requirement": t["requirement"], "params": t["params"], "returns": t["returns"], "public_examples": [{"input": case, "output": oracle(t, case)} for case in t["examples"]], "proof_lang_limitation": t.get("unsupported")} for t in TASKS]
    (args.out / "suite.json").write_text(json.dumps(public, indent=2))
    provenance = {"verus_release": "0.2026.10.04.426d8b0", "release_archive_sha256": "624018662868563a7bec0dd07be5e4dd0c3d61124b4b55105765884bf2d4d1a0", "files": {path: hashlib.sha256(Path(path).read_bytes()).hexdigest() for path in ["scripts/calibration.py", "scripts/calibration_tasks.py", "scripts/calibration_sandbox.py", "scripts/model_transport.py", "benchmarks/calibration/PROTOCOL.md"]}, "setup_effort_limit": "reference validation time measured below; agent authoring/setup effort is not a controlled human-hours measurement"}
    with tempfile.TemporaryDirectory(dir="/tmp/opencode") as work:
        provenance["rustc"] = sandbox(work,["/toolchain/bin/rustc", "--version"],args.toolchain,args.verus)["stdout"]
        provenance["verus"] = sandbox(work,["/verus/rust_verify", "--version"],args.toolchain,args.verus)["stdout"]
    (args.out / "provenance.json").write_text(json.dumps(provenance, indent=2))
    records = []
    for task in TASKS:
        for arm in ("proof", "rust", "verus"):
            if arm == "proof" and "unsupported" in task:
                records.append({"task": task["id"], "arm": arm, "status": "unsupported", "reason": task["unsupported"]})
                continue
            body = task.get("verus_reference", task["reference"]) if arm == "verus" else task["reference"]
            result = evaluate(args, task, arm, body, hidden_cases(task), args.out / f"{task['id']}-{arm}")
            records.append({"task": task["id"], "arm": arm, "status": "passed" if result["accepted"] else "failed", "result": result})
            if result["accepted"]:
                seed = evaluate(args, task, arm, task["seed"], hidden_cases(task), args.out / f"{task['id']}-{arm}-seed")
                mutation = "false" if task["returns"] == "bool" else "(0, 0)" if task["returns"] == "(u64, u64)" else "0"
                mutant = evaluate(args, task, arm, mutation, hidden_cases(task), args.out / f"{task['id']}-{arm}-mutation")
                records[-1]["seed"] = seed
                records[-1]["mutation"] = mutant
                if seed["accepted"] != (task["kind"] == "refactor") or mutant["accepted"]:
                    records[-1]["status"] = "preflight-failed"
            print(task["id"], arm, records[-1]["status"], flush=True)
            (args.out / "progress.json").write_text(json.dumps(records, indent=2))
    (args.out / "references.json").write_text(json.dumps(records, indent=2))
    (args.out / "setup.json").write_text(json.dumps({"reference_validation_seconds": time.monotonic()-prepared_at, "supported_cells": sum(r["status"] == "passed" for r in records), "total_cells": len(records)}, indent=2))
    if any(r["status"] not in ("passed", "unsupported") for r in records):
        raise SystemExit(1)
    if args.trials:
        run_trials(args)


def run_trials(args):
    model = {"providerID": "openai", "id": "gpt-6-astra", "variant": "medium"}
    trials = []
    arms = ["proof", "rust", "verus"]
    for repetition in range(2):
        for index, task in enumerate(TASKS):
            order = (index + repetition) % 3
            for arm in arms[order:] + arms[:order]:
                if arm == "proof" and "unsupported" in task:
                    trials.append({"task": task["id"], "arm": arm, "repetition": repetition, "status": "unsupported", "reason": task["unsupported"]})
                    continue
                directory = args.out / f"trial-{repetition}-{task['id']}-{arm}"
                directory.mkdir()
                started = time.monotonic()
                body = task["seed"]
                history, proposals = [], []
                record = {"task": task["id"], "arm": arm, "repetition": repetition, "status": "running", "proposals": proposals}
                try:
                    visible = evaluate(args, task, arm, body, task["examples"], directory / "initial-feedback")
                    for attempt in range(5):
                        if time.monotonic() - started >= 600:
                            raise TimeoutError("trial exceeded ten-minute limit")
                        instructions = "Return exactly one JSON object with a body string replacing candidate's implementation. Preserve signatures and contracts. No tools, declarations, comments, attributes, string literals, unsafe code or proof bypasses. Rust/Verus may use locals, loops, returns; Verus may use checked proof assertions, reveal and loop invariants. Proof-lang supports pure expressions, if/else and checked arithmetic, but no locals or loops. Do not add tests or main. Satisfy all inputs, not only examples. This is a " + task["kind"] + " task, and an initially passing example run does not mean the requested change is done."
                        payload = {"instructions": instructions, "language": arm, "requirement": task["requirement"], "mathematical_postcondition": task["verus_ensures"], "spec_definitions": FITS_SPEC if task["id"] == "batch-admission" else "", "source": source(task, arm, body), "examples": [{"input": case, "output": oracle(task,case)} for case in task["examples"]], "feedback": {key: visible[key] for key in ("accepted", "diagnostics")}, "history": history, "proposal_number": attempt+1, "proposal_limit": 5}
                        prompt = json.dumps(payload)
                        (directory / f"attempt-{attempt}.prompt.json").write_text(prompt)
                        model_start = time.monotonic()
                        response = generate(args.opencode, model, prompt, min(120, 600-(time.monotonic()-started)))
                        model_ms = (time.monotonic()-model_start)*1000
                        (directory / f"attempt-{attempt}.response.json").write_text(json.dumps(response, indent=2))
                        try:
                            parsed = json.loads(response["text"])
                            if not isinstance(parsed, dict) or set(parsed) != {"body"}:
                                raise ValueError("expected only the body field")
                            body = checked_body(parsed["body"], arm)
                        except (ValueError, TypeError) as error:
                            visible = {"accepted": False, "diagnostics": [{"code": "proposal-shape", "message": str(error)}]}
                        else:
                            visible = evaluate(args, task, arm, body, task["examples"], directory / f"attempt-{attempt}")
                        proposals.append({"attempt": attempt+1, "usage": response["usage"], "model_ms": model_ms, "feedback": visible, "prompt_sha256": digest(prompt), "response_sha256": digest(response["text"])})
                        history.append({"response": response["text"], "feedback": {key: visible[key] for key in ("accepted", "diagnostics")}})
                        if visible["accepted"]:
                            break
                    hidden = evaluate(args, task, arm, body, hidden_cases(task), directory / "hidden")
                    record.update(status="completed", hidden_success=hidden["accepted"], visible_success=visible["accepted"], hidden=hidden, usage=sum_usage(proposals), elapsed_ms=(time.monotonic()-started)*1000)
                except (RuntimeError, TimeoutError, subprocess.TimeoutExpired) as error:
                    record.update(status="infrastructure-blocked", error=str(error), usage=sum_usage(proposals), elapsed_ms=(time.monotonic()-started)*1000)
                (directory / "trial.json").write_text(json.dumps(record, indent=2))
                trials.append(record)
                (args.out / "trials-progress.json").write_text(json.dumps(trials, indent=2))
                print(record["task"], arm, repetition, record["status"], "proposals", len(proposals), "hidden", record.get("hidden_success"), flush=True)
    summaries = []
    for arm in arms:
        selected = [trial for trial in trials if trial["arm"] == arm]
        complete = [trial for trial in selected if trial["status"] == "completed"]
        measured = [trial for trial in selected if "usage" in trial]
        summaries.append({"arm": arm, "scheduled": len(selected), "supported": sum(t["status"] != "unsupported" for t in selected), "completed": len(complete), "hidden_successes": sum(t["hidden_success"] for t in complete), "false_acceptances": sum(t["visible_success"] and not t["hidden_success"] for t in complete), "proposals": sum(len(t.get("proposals",[])) for t in selected), "usage": sum_usage(measured)})
    result = {"kind": "six-task-calibration", "model": model, "repetitions": 2, "summaries": summaries, "trials": trials, "limitations": ["small calibration, not frozen effectiveness evaluation", "different language support coverage; do not compare raw totals as equal work", "hidden boundary/random tests are not universal proofs", "source verification does not establish native compiler correctness", "human setup effort and billing not measured; report token components separately"]}
    (args.out / "summary.json").write_text(json.dumps(result, indent=2))
    print(json.dumps(summaries, indent=2))


if __name__ == "__main__":
    main()
