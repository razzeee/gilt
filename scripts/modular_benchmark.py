#!/usr/bin/env python3
"""Compare concrete expansion with contract-based verification on a fixed call DAG."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import statistics
import subprocess
import time


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--proof", default="target/release/gilt")
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--rounds", type=int, default=3)
    args = parser.parse_args()
    if not 1 <= args.rounds <= 20:
        parser.error("rounds must be in 1..20")
    executable = Path(args.proof).resolve()
    output = args.out.resolve()
    output.mkdir(parents=True, exist_ok=False)
    declarations = ["fn f0(x: u64) -> u64 ensures result == x; { x }"]
    for index in range(1, 9):
        declarations.append(f"fn f{index}(x: u64) -> u64 ensures result == x; {{ if f{index-1}(x) == x {{ f{index-1}(x) }} else {{ 0 }} }}")
    source = output / "call-dag.proof"
    source.write_text("\n".join(declarations) + "\n")
    reports = {}
    samples = {"inline": [], "modular": []}
    for round_number in range(args.rounds):
        modes = ("inline", "modular") if round_number % 2 == 0 else ("modular", "inline")
        for mode in modes:
            command = [str(executable), "prove", str(source), "--json"]
            if mode == "modular":
                command.append("--modular")
            if round_number == 0:
                command.extend(["--emit", str(output / mode)])
            started = time.perf_counter()
            result = subprocess.run(command, text=True, capture_output=True, timeout=120)
            elapsed = (time.perf_counter() - started) * 1000
            assert result.returncode == 0, (mode, result.stdout, result.stderr)
            report = json.loads(result.stdout)
            assert report["status"] == "passed" and len(report["functions"]) == 9
            reports[mode] = report
            samples[mode].append(elapsed)
    summaries = []
    for mode in ("inline", "modular"):
        evidence = output / mode
        report = reports[mode]
        query_bytes = 0
        for name, digest in report["query_sha256"].items():
            query = evidence / name
            assert hashlib.sha256(query.read_bytes()).hexdigest() == digest
            query_bytes += query.stat().st_size
            replay = subprocess.run([os.environ.get("GILT_Z3", os.environ.get("PROOF_Z3", "z3")), "-smt2", str(query)], text=True, capture_output=True, timeout=15)
            assert replay.returncode == 0 and not replay.stderr
            assert replay.stdout.strip() == ("sat" if ".reachable." in name else "unsat")
        summaries.append({"mode": mode, "solver_queries": report["solver_queries"], "query_bytes": query_bytes, "median_process_ms": statistics.median(samples[mode]), "samples_process_ms": samples[mode]})
    # Body-only refactoring must not alter any caller's modular obligations.
    refactored = output / "refactored.proof"
    refactored.write_text(source.read_text().replace("{ x }", "{ x + 0 }", 1))
    result = subprocess.run([str(executable), "prove", str(refactored), "--modular", "--json"], text=True, capture_output=True, timeout=120)
    assert result.returncode == 0, result.stdout
    changed = json.loads(result.stdout)
    unchanged_callers = []
    for index in range(1, 9):
        name = f"f{index}.violation.smt2"
        assert changed["query_sha256"][name] == reports["modular"]["query_sha256"][name]
        unchanged_callers.append(f"f{index}")
    summary = {"schema_version": 1, "kind": "modular-call-dag-benchmark", "source_sha256": reports["modular"]["source_sha256"], "solver": reports["modular"]["solver"], "rounds": args.rounds, "summaries": summaries, "caller_obligations_unchanged_after_leaf_refactor": unchanged_callers, "limitations": ["synthetic call DAG with strong contracts; not general project or agent performance", "SMT translation and Z3 remain trusted"]}
    (output / "summary.json").write_text(json.dumps(summary, indent=2) + "\n")
    print(json.dumps(summary, indent=2))


if __name__ == "__main__":
    main()
