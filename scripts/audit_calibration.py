#!/usr/bin/env python3
"""Reconstruct calibration grades and usage from retained model/build artifacts."""
import argparse
import hashlib
import json
import re
from pathlib import Path
from calibration import checked_body, hidden_cases
from calibration_tasks import TASKS, source, oracle
from model_transport import sum_usage


def sha(text):
    return hashlib.sha256(text.encode()).hexdigest()


def audit(root):
    summary = json.loads((root / "summary.json").read_text())
    references = json.loads((root / "references.json").read_text())
    assert len(references) == 18
    assert sum(r["status"] == "passed" for r in references) == 16
    assert sum(r["status"] == "unsupported" for r in references) == 2
    for record in references:
        if record["status"] == "passed":
            assert not record["mutation"]["accepted"]
    assert len(summary["trials"]) == 36
    seen = set()
    unchanged = []
    for trial in summary["trials"]:
        key = (trial["task"], trial["arm"], trial["repetition"])
        assert key not in seen
        seen.add(key)
        task = next(t for t in TASKS if t["id"] == trial["task"])
        if trial["status"] == "unsupported":
            assert trial["arm"] == "proof" and "unsupported" in task
            continue
        directory = root / f"trial-{trial['repetition']}-{trial['task']}-{trial['arm']}"
        assert json.loads((directory / "trial.json").read_text()) == trial
        body = task["seed"]
        for index, proposal in enumerate(trial["proposals"]):
            prompt = (directory / f"attempt-{index}.prompt.json").read_text()
            response = json.loads((directory / f"attempt-{index}.response.json").read_text())
            assert sha(prompt) == proposal["prompt_sha256"]
            assert sha(response["text"]) == proposal["response_sha256"]
            assert response["usage"] == proposal["usage"]
            assert response["model"] == summary["model"]
            try:
                candidate = json.loads(response["text"])
                if set(candidate) == {"body"}:
                    body = checked_body(candidate["body"], trial["arm"])
            except (ValueError, TypeError):
                pass
        assert sum_usage(trial["proposals"]) == trial["usage"]
        if trial["status"] != "completed":
            continue
        suffix = "proof" if trial["arm"] == "proof" else "rs"
        assert (directory / "hidden" / f"candidate.{suffix}").read_text() == source(task, trial["arm"], body)
        if trial["hidden_success"]:
            execution = json.loads((directory / "hidden" / "execution.json").read_text())
            actual = [json.loads(line) for line in execution["stdout"].splitlines()]
            expected = [oracle(task, case) for case in hidden_cases(task)]
            assert execution["exit"] == 0
            assert json.dumps(actual) == json.dumps(expected)
        if task["kind"] == "refactor" and re.sub(r"\s+", "", body) == re.sub(r"\s+", "", task["seed"]):
            unchanged.append(list(key))
    for totals in summary["summaries"]:
        trials = [t for t in summary["trials"] if t["arm"] == totals["arm"]]
        assert sum_usage([t for t in trials if "usage" in t]) == totals["usage"]
        assert sum(t.get("hidden_success", False) for t in trials) == totals["hidden_successes"]
    common = []
    for arm in ("proof", "rust", "verus"):
        selected = [t for t in summary["trials"] if t["arm"] == arm and t["task"] in [x["id"] for x in TASKS if "unsupported" not in x]]
        common.append({"arm": arm, "scheduled": len(selected), "completed": sum(t["status"] == "completed" for t in selected), "hidden_successes": sum(t.get("hidden_success",False) for t in selected), "proposals": sum(len(t.get("proposals",[])) for t in selected), "usage": sum_usage([t for t in selected if "usage" in t])})
    return {"audit": "passed", "common_four_task_comparison": common, "unchanged_refactor_outputs": unchanged, "warning": "hidden behavioral success alone does not establish a meaningful refactor or general productivity"}


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("directory", type=Path)
    args = parser.parse_args()
    report = audit(args.directory)
    print(json.dumps(report, indent=2))
