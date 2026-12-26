#!/usr/bin/env python3
"""Exercise structural merges, textual conflicts, stale bases and semantic interference."""
import argparse
import json
from pathlib import Path
import subprocess


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--proof", default="target/debug/gilt")
    parser.add_argument("--out", required=True, type=Path)
    args = parser.parse_args()
    root = Path(__file__).resolve().parent.parent
    proof = Path(args.proof).resolve()
    output = args.out.resolve()
    output.mkdir(parents=True, exist_ok=False)
    results = []

    def run(name, command, expected=True, code=None):
        result = subprocess.run([str(proof), *map(str, command), "--json"], text=True, capture_output=True, timeout=120)
        assert result.returncode == (0 if expected else 1), (name, result.stdout, result.stderr)
        report = json.loads(result.stdout)
        assert report["status"] == ("passed" if expected else "failed")
        if code:
            assert any(d["code"] == code for d in report["diagnostics"]), report
        (output / f"{name}.report.json").write_text(json.dumps(report, indent=2) + "\n")
        results.append({"scenario":name,"status":report["status"],"applied_functions":report.get("applied_functions",[]),"impacted_functions":report.get("impacted_functions",[]),"solver_queries":report.get("solver_queries",sum(p["solver_queries"] for p in report.get("proofs",[]))),"cache_hits":report.get("cache_hits",sum(p["cache_hits"] for p in report.get("proofs",[])))})
        return report

    # Deliberately put independent functions on one line: line-based merge conflicts.
    original = (root / "examples/transfer.proof").read_text()
    base_text = " ".join(original.splitlines()) + "\n"
    # Locate by the actual formatter's expression spelling, without editing contracts.
    debit_body = original.split("fn debit(", 1)[1].split("\n{\n", 1)[1].split("\n}", 1)[0].strip()
    credit_body = original.split("fn credit(", 1)[1].split("\n{\n", 1)[1].split("\n}", 1)[0].strip()
    left_text = base_text.replace(debit_body, "if !can_transfer(sender, recipient, amount, authorized) { sender } else { sender - amount }", 1)
    right_text = base_text.replace(credit_body, "if !can_transfer(sender, recipient, amount, authorized) { recipient } else { recipient + amount }", 1)
    paths = {name: output / f"{name}.proof" for name in ("base", "left", "right")}
    for name, text in [("base",base_text),("left",left_text),("right",right_text)]:
        paths[name].write_text(text)
    baseline = root / "examples/transfer.contracts.json"
    a, b = output / "left.chunk.json", output / "right.chunk.json"
    run("left", ["chunk", paths["base"], paths["left"], "--baseline", baseline, "--out", a])
    run("right", ["chunk", paths["base"], paths["right"], "--baseline", baseline, "--out", b])
    text_merge = subprocess.run(["git", "merge-file", "-p", str(paths["left"]), str(paths["base"]), str(paths["right"])], text=True, capture_output=True)
    assert text_merge.returncode == 1, text_merge
    (output / "textual-conflict.txt").write_text(text_merge.stdout)
    merged = output / "merged.proof"
    run("structural-merge", ["merge", paths["base"], a, b, "--baseline", baseline, "--out", merged])
    reversed_output = output / "reversed.proof"
    run("reverse-order", ["merge", paths["base"], b, a, "--baseline", baseline, "--out", reversed_output])
    assert merged.read_bytes() == reversed_output.read_bytes()
    stale = output / "stale.proof"
    stale.write_text(base_text + "\n")
    rejected = output / "stale-merged.proof"
    run("stale", ["merge", stale, a, "--baseline", baseline, "--out", rejected], False, "chunk-stale")
    assert not rejected.exists()

    # Both edits satisfy weak local contracts and the global invariant separately.
    # Together they violate that invariant; full merge verification must catch it.
    global_base = output / "global-base.proof"
    global_text = "fn left() -> u8 ensures result <= 1; { 0 } fn right() -> u8 ensures result <= 1; { 0 } fn invariant() -> bool ensures result; { left() + right() <= 1 }\n"
    global_base.write_text(global_text)
    global_baseline = output / "global.contracts.json"
    run("global-baseline", ["baseline", global_base, "--out", global_baseline])
    artifacts = []
    for name in ("left", "right"):
        candidate = output / f"global-{name}.proof"
        candidate.write_text(global_text.replace(f"fn {name}() -> u8 ensures result <= 1; {{ 0 }}", f"fn {name}() -> u8 ensures result <= 1; {{ 1 }}"))
        artifact = output / f"global-{name}.chunk.json"
        run(f"global-{name}", ["chunk", global_base, candidate, "--baseline", global_baseline, "--out", artifact])
        artifacts.append(artifact)
    failed_output = output / "invalid-merge.proof"
    report = run("semantic-interference", ["merge", global_base, *artifacts, "--baseline", global_baseline, "--out", failed_output], False)
    assert not failed_output.exists()
    assert any(d["code"] == "postcondition" for d in report["proofs"][-1]["diagnostics"])
    summary = {"schema_version":1,"kind":"synthetic-chunk-merge-demonstration","textual_merge_conflicts":1,"disjoint_structural_merge":"passed","semantic_interference":"rejected","results":results,"limitations":["constructed line-conflict example, not a real-world conflict-rate benchmark","function-body chunks only; no arbitrary Git merge driver"]}
    (output / "summary.json").write_text(json.dumps(summary, indent=2) + "\n")
    print(json.dumps(summary, indent=2))


if __name__ == "__main__":
    main()
