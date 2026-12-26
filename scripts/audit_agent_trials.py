#!/usr/bin/env python3
"""Audit retained trial artifacts and reconstruct raw token-component totals."""
import argparse
import hashlib
import json
from pathlib import Path
from model_transport import sum_usage


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def audit(root):
    summary = json.loads((root / "summary.json").read_text())
    if summary.get("transport") != "session":
        raise ValueError("measured session evidence required")
    seen = set()
    for trial in summary["trials"]:
        assert trial["id"] not in seen
        seen.add(trial["id"])
        directory = root / trial["id"]
        assert json.loads((directory / "trial.json").read_text()) == trial
        assert sha(directory / "candidate.proof") == trial["final_source_sha256"]
        grade = json.loads((directory / "hidden-grade.json").read_text())
        assert grade["source_sha256"] == trial["final_source_sha256"]
        assert (grade["status"] == "passed") == trial["hidden_success"]
        assert len(trial["records"]) == trial["attempts"]
        for record in trial["records"]:
            index = record["attempt"] - 1
            assert sha(directory / f"attempt-{index}.prompt.json") == record["prompt_sha256"]
            assert sha(directory / f"attempt-{index}.response.txt") == record["response_sha256"]
            measured = json.loads((directory / f"attempt-{index}.usage.json").read_text())
            assert measured["text"] == (directory / f"attempt-{index}.response.txt").read_text()
            assert measured["usage"] == record["usage"]
            assert measured["model"] == summary["model"]
            assert measured["finish"] == "stop"
        assert sum_usage(trial["records"]) == trial["usage"]
    assert len(seen) == 3 * 2 * summary["repetitions"]
    for mode in summary["summaries"]:
        selected = [trial for trial in summary["trials"] if trial["feedback"] == mode["feedback"]]
        assert sum_usage(selected) == mode["usage"]
        assert sum(t["hidden_success"] for t in selected) == mode["hidden_successes"]
        assert sum(t["attempts"] for t in selected) == mode["total_attempts"]
    return summary["summaries"]


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("directory", type=Path)
    args = parser.parse_args()
    print(json.dumps({"audit": "passed", "summaries": audit(args.directory)}, indent=2))
