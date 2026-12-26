#!/usr/bin/env python3
"""Prove the transfer policy, reject mutations, and replay every saved SMT query."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess


def replace_body(source, name, expression):
    start = source.index("\n{\n", source.index(f"fn {name}(")) + 3
    end = source.index("\n}\n", start)
    return source[:start] + f"    {expression}" + source[end:]


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--proof", default="target/debug/gilt")
    parser.add_argument("--out", required=True, type=Path, help="new evidence directory")
    args = parser.parse_args()
    root = Path(__file__).resolve().parent.parent
    executable = Path(args.proof).resolve()
    output = args.out.resolve()
    output.mkdir(parents=True, exist_ok=False)
    source = (root / "examples/transfer.proof").read_text()
    baseline = root / "examples/transfer.contracts.json"
    maximum = "18446744073709551615"
    refactored = replace_body(source, "debit", "if !can_transfer(sender, recipient, amount, authorized) { sender } else { sender - amount }")
    bypass = replace_body(source, "can_transfer", f"(authorized || amount > 0) && amount <= sender && amount <= {maximum} - recipient")
    arithmetic = replace_body(source, "debit", "if can_transfer(sender, recipient, amount, authorized) { sender + amount } else { sender }")
    start = source.index("    ensures", source.index("fn debit("))
    end = source.index("\n{\n", start)
    weakened = source[:start] + "    ensures true;" + source[end:]
    scenarios = [
        ("original", source, True, True, None),
        ("refactor", refactored, True, True, None),
        ("authorization-bypass", bypass, True, False, "postcondition"),
        ("arithmetic-regression", arithmetic, True, False, None),
        ("weakened-unprotected", weakened, False, True, None),
        ("weakened-protected", weakened, True, False, "contract-changed"),
    ]
    summaries = []
    for name, text, protected, expected, code in scenarios:
        path = output / f"{name}.proof"
        path.write_text(text)
        evidence = output / name
        command = [str(executable), "prove", str(path), "--json", "--emit", str(evidence)]
        if protected:
            command.extend(["--baseline", str(baseline)])
        result = subprocess.run(command, capture_output=True, text=True, timeout=120)
        report = json.loads(result.stdout)
        passed = report["status"] == "passed"
        assert result.returncode == (0 if expected else 1), (name, result.stdout, result.stderr)
        assert passed == expected, (name, report)
        if code:
            assert any(d["code"] == code for d in report["diagnostics"]), (name, report)
        if name in ("authorization-bypass", "arithmetic-regression"):
            assert any(f["counterexample_replayed"] for f in report["functions"]), (name, report)
        if name == "authorization-bypass":
            counterexample = next(d["counterexample"] for d in report["diagnostics"] if "counterexample" in d)
            assert counterexample["authorized"] is False and counterexample["amount"] > 0
        assert report["source_sha256"] == hashlib.sha256((evidence / "source.proof").read_bytes()).hexdigest()
        if protected:
            assert report["baseline_sha256"] == hashlib.sha256((evidence / "baseline.json").read_bytes()).hexdigest()
        query_results = {}
        for query_name, expected_hash in report["query_sha256"].items():
            query = evidence / query_name
            assert hashlib.sha256(query.read_bytes()).hexdigest() == expected_hash
            replay = subprocess.run([os.environ.get("GILT_Z3", os.environ.get("PROOF_Z3", "z3")), "-smt2", str(query)], capture_output=True, text=True, timeout=15)
            assert replay.returncode == 0 and not replay.stderr, (name, query_name, replay)
            status = replay.stdout.splitlines()[0]
            function_name, obligation, _ = query_name.split(".")
            function = next(f for f in report["functions"] if f["name"] == function_name)
            expected_status = function["non_vacuity"] if obligation == "reachable" else function["counterexample_query"]
            assert status == expected_status and status in ("sat", "unsat"), (name, query_name, replay.stdout)
            query_results[query_name] = status
        summaries.append({"scenario": name, "protected": protected, "expected": "passed" if expected else "failed", "observed": report["status"], "source_sha256": report["source_sha256"], "solver": report["solver"], "functions": report["functions"], "tests_passed": report["tests_passed"], "diagnostics": report["diagnostics"], "queries_replayed": query_results})
        print(f"{name}: {report['status']} (expected); {len(query_results)} solver queries replayed")
    summary = {"schema_version": 1, "claim": "pure transfer policy: checked arithmetic, balance conservation, authorization and rejection invariants over all 2^193 inputs", "scenarios": summaries}
    (output / "summary.json").write_text(json.dumps(summary, indent=2) + "\n")
    print(f"Evidence: {output}")


if __name__ == "__main__":
    main()
