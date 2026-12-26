import argparse
import hashlib
import json
import os
from pathlib import Path
import statistics
import subprocess
import tempfile
import time


def obligations(directory, mode="inline"):
    report = json.loads((directory / "report.json").read_text())
    expected_mode = "modular" if mode == "modular" else "inline"
    if report["proof_mode"] != expected_mode or not report["functions"]:
        raise ValueError(f"expected a {expected_mode} proof with functions")
    for function in report["functions"]:
        checks = [
            ("reachable", "non_vacuity"),
            ("violation", "counterexample_query"),
        ]
        if function["counterexample_query"] == "sat":
            if mode == "modular":
                checks.append(("concrete-violation", "concrete_counterexample_query"))
            if function.get(checks[-1][1]) != "unsat" and not function["counterexample_replayed"]:
                raise ValueError("unreplayed violation")
        queries = []
        for suffix, key in checks:
            name = f"{function['name']}.{suffix}.smt2"
            query = (directory / name).read_bytes()
            if hashlib.sha256(query).hexdigest() != report["query_sha256"][name]:
                raise ValueError(f"{name}: wrong query hash")
            timeout = b"(set-option :timeout 5000)\n"
            if query.count(timeout) != 1 or function.get(key) not in ("sat", "unsat"):
                raise ValueError(f"{name}: incomplete or unsupported query")
            queries.append((name, function[key], query.replace(timeout, b"")))
        if mode != "paired":
            yield from queries
            continue
        (_, first, reach), (_, second, failure) = queries
        lines = reach.splitlines(keepends=True)
        prefix = b"".join(lines[:-2])
        if not prefix or not failure.startswith(prefix) or not lines[-2].startswith(b"(assert "):
            raise ValueError("inconsistent inline proof prefix")
        pair = prefix + b"(push 1)\n" + b"".join(lines[-2:]) + b"(pop 1)\n" + failure[len(prefix):]
        yield f"{function['name']}.paired.smt2", f"{first} {second}", pair


def measure(command, query):
    start = time.perf_counter_ns()
    try:
        run = subprocess.run(command, input=query, capture_output=True, timeout=10)
    except subprocess.TimeoutExpired:
        return {"answer": "timeout"}
    elapsed = time.perf_counter_ns() - start
    answer = run.stdout.strip()
    if b"unsupported" in answer.splitlines():
        return {"answer": "unsupported"}
    answers = answer.splitlines()
    if (run.returncode or run.stderr or not answers
            or len(answers) != query.count(b"(check-sat)")
            or any(a not in (b"sat", b"unsat", b"unknown") for a in answers)):
        return {
            "answer": "error",
            "detail": (run.stderr + run.stdout)[:300].decode(errors="replace"),
        }
    return {"answer": b" ".join(answers).decode(), "ns": elapsed}


def compare(directory, z3, cvc5, rounds, mode="inline"):
    commands = {
        "z3": [z3, "-in", "-smt2", "-t:5000"],
        "cvc5": [cvc5, "--lang=smt2", "--tlimit-per=5000"],
    }
    if mode == "paired":
        commands["cvc5"].append("--incremental")
    rows = []
    for i, (name, expected, query) in enumerate(obligations(directory, mode)):
        samples = {key: [] for key in commands}
        for n in range(rounds):
            for key in reversed(commands) if (i + n) % 2 else commands:
                samples[key].append(measure(commands[key], query))
        matched = all(
            s["answer"] == expected for group in samples.values() for s in group
        )
        medians = {
            key: statistics.median(s["ns"] for s in group)
            for key, group in samples.items()
            if all(s["answer"] == expected for s in group)
        }
        rows.append(
            {
                "query": name,
                "sha256": hashlib.sha256(query).hexdigest(),
                "expected": expected,
                "matched": matched,
                "samples": samples,
                "median_ns": medians,
            }
        )
    return rows


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("source", type=Path)
    parser.add_argument("--gilt", default="gilt")
    parser.add_argument("--z3", default=os.environ.get("GILT_Z3", "z3"))
    parser.add_argument("--cvc5", default="cvc5")
    parser.add_argument("--rounds", type=int, default=3)
    parser.add_argument("--mode", choices=["inline", "paired", "modular"], default="inline")
    args = parser.parse_args()
    if args.rounds < 1:
        parser.error("expected a positive round count")
    with tempfile.TemporaryDirectory() as tmp:
        directory = Path(tmp) / "proof"
        result = subprocess.run(
            [args.gilt, "prove", args.source, "--emit", directory, "--json"]
            + (["--modular"] if args.mode == "modular" else []),
            env=dict(os.environ, GILT_Z3=args.z3),
            stdout=subprocess.PIPE,
        )
        if result.returncode not in (0, 1):
            raise SystemExit("could not produce proof queries")
        rows = compare(directory, args.z3, args.cvc5, args.rounds, args.mode)
        versions = {
            key: subprocess.check_output([exe, "--version"], text=True).splitlines()[0]
            for key, exe in (("z3", args.z3), ("cvc5", args.cvc5))
        }
        print(
            json.dumps(
                {
                    "versions": versions,
                    "mode": args.mode,
                    "source_status": json.loads(result.stdout)["status"],
                    "rows": rows,
                }
            )
        )
        return 0 if all(row["matched"] for row in rows) else 1


if __name__ == "__main__":
    raise SystemExit(main())
