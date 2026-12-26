import argparse
import hashlib
import json
import os
from pathlib import Path
import statistics
import subprocess
import tempfile
import time


def obligations(directory):
    report = json.loads((directory / "report.json").read_text())
    if report["proof_mode"] != "inline" or not report["functions"]:
        raise ValueError("expected an inline proof with functions")
    for function in report["functions"]:
        if (
            function["counterexample_query"] == "sat"
            and not function["counterexample_replayed"]
        ):
            raise ValueError("unreplayed violation")
        for suffix, key in (
            ("reachable", "non_vacuity"),
            ("violation", "counterexample_query"),
        ):
            name = f"{function['name']}.{suffix}.smt2"
            query = (directory / name).read_bytes()
            if hashlib.sha256(query).hexdigest() != report["query_sha256"][name]:
                raise ValueError(f"{name}: wrong query hash")
            timeout = b"(set-option :timeout 5000)\n"
            if query.count(timeout) != 1 or function[key] not in ("sat", "unsat"):
                raise ValueError(f"{name}: incomplete or unsupported query")
            yield name, function[key], query.replace(timeout, b"")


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
    if run.returncode or run.stderr or answer not in (b"sat", b"unsat", b"unknown"):
        return {
            "answer": "error",
            "detail": (run.stderr + run.stdout)[:300].decode(errors="replace"),
        }
    return {"answer": answer.decode(), "ns": elapsed}


def compare(directory, z3, cvc5, rounds):
    commands = {
        "z3": [z3, "-in", "-smt2", "-t:5000"],
        "cvc5": [cvc5, "--lang=smt2", "--tlimit-per=5000"],
    }
    rows = []
    for i, (name, expected, query) in enumerate(obligations(directory)):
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
    args = parser.parse_args()
    if args.rounds < 1:
        parser.error("expected a positive round count")
    with tempfile.TemporaryDirectory() as tmp:
        directory = Path(tmp) / "proof"
        result = subprocess.run(
            [args.gilt, "prove", args.source, "--emit", directory, "--json"],
            env=dict(os.environ, GILT_Z3=args.z3),
            stdout=subprocess.PIPE,
        )
        if result.returncode not in (0, 1):
            raise SystemExit("could not produce proof queries")
        rows = compare(directory, args.z3, args.cvc5, args.rounds)
        versions = {
            key: subprocess.check_output([exe, "--version"], text=True).splitlines()[0]
            for key, exe in (("z3", args.z3), ("cvc5", args.cvc5))
        }
        print(
            json.dumps(
                {
                    "versions": versions,
                    "source_status": json.loads(result.stdout)["status"],
                    "rows": rows,
                }
            )
        )
        return 0 if all(row["matched"] for row in rows) else 1


if __name__ == "__main__":
    raise SystemExit(main())
