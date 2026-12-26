#!/usr/bin/env python3
"""Actual bounded proposal/feedback agents with measured one-step sessions.

No tools or repository access are given to the model. The host retains the baseline,
grader, source assembly, and attempt budget. This is not a full coding-agent trial.
The legacy stateless transport remains available for reproducing earlier runs.
"""
import argparse
import hashlib
import json
from pathlib import Path
import re
import subprocess
import time
from model_transport import PROFILE, generate, sum_usage


def digest(text):
    return hashlib.sha256(text.encode()).hexdigest()


def public_feedback(report, compact=False):
    if not compact:
        return report
    # Preserve every diagnostic/counterexample. Remove report provenance and
    # successful obligations; the host retains full reports as evidence.
    result = {"status": report["status"], "diagnostics": report["diagnostics"], "tests_passed": report.get("tests_passed", 0)}
    failed = [{"name": f["name"], "status": f["status"]} for f in report.get("functions", []) if f["status"] != "verified"]
    if failed:
        result["failed_functions"] = failed
    return result


def body_span(source, function):
    start = source.index("\n{\n", source.index(f"fn {function}(")) + 3
    return start, source.index("\n}\n", start)


def candidate_source(base, function, body):
    if not isinstance(body, str) or not 0 < len(body) <= 16_384:
        raise ValueError("body must be a nonempty string of at most 16384 characters")
    if "//" in body or re.search(r"\b(fn|test|requires|ensures)\b", body):
        raise ValueError("return only an expression, without declarations, contracts, tests or comments")
    stack = []
    for char in body:
        if char in "({":
            stack.append(char)
        elif char in ")}":
            if not stack or stack.pop() != {"}": "{", ")": "("}[char]:
                raise ValueError("unbalanced expression delimiters")
    if stack:
        raise ValueError("unbalanced expression delimiters")
    start, end = body_span(base, function)
    return base[:start] + "    " + body.strip() + base[end:]


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--proof", default="target/release/gilt")
    parser.add_argument("--opencode", default="opencode")
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--repetitions", type=int, default=2)
    parser.add_argument("--attempts", type=int, default=3)
    parser.add_argument("--timeout", type=int, default=90)
    parser.add_argument("--provider", default="openai")
    parser.add_argument("--model", default="gpt-6-astra")
    parser.add_argument("--variant", default="medium")
    parser.add_argument("--transport", choices=("stateless", "session"), default="session")
    parser.add_argument("--feedback-format", choices=("full", "compact"), default="full")
    args = parser.parse_args()
    if not 1 <= args.repetitions <= 10 or not 1 <= args.attempts <= 5 or not 1 <= args.timeout <= 300:
        parser.error("repetitions 1..10, attempts 1..5, timeout 1..300 seconds required")
    root = Path(__file__).resolve().parent.parent
    proof = str(Path(args.proof).resolve())
    output = args.out.resolve()
    output.mkdir(parents=True, exist_ok=False)
    base = (root / "examples/transfer.proof").read_text()
    protected = (root / "examples/transfer.contracts.json").read_text()
    baseline = output / "trusted-baseline.json"
    baseline.write_text(protected)
    workload_text = (root / "benchmarks/changes.json").read_text()
    tasks = [case for case in json.loads(workload_text)["cases"] if not case["expected_valid"]]
    model = {"providerID": args.provider, "id": args.model, "variant": args.variant}
    instructions = (
        "You are a bounded programming repair agent. Repair only the designated function body "
        "so the entire program meets its existing contracts for every input. The initial program "
        "contains a real defect even if its examples pass. Do not change signatures, contracts, "
        "other functions, or tests. Return exactly a JSON object with one key, body, whose value "
        "is the replacement expression, with no Markdown. Language: pure u64/bool functions; "
        "checked unsigned arithmetic at every executable operation; arbitrary-precision integer "
        "arithmetic in specifications; short-circuit && and ||; if c { a } else { b }; no loops, "
        "local variables, statements or implicit conversions. result exists only in postconditions. "
        "You have no filesystem, shell, network, or other tools. Use only the provided program "
        "and feedback. This task has a strict proposal limit."
    )
    trials = []

    def evaluate(path, mode):
        command = [proof, "samples" if mode == "examples" else "prove", str(path), "--json"]
        if mode != "examples":
            command += ["--modular", "--baseline", str(baseline)]
        started = time.perf_counter()
        result = subprocess.run(command, text=True, capture_output=True, timeout=60)
        if result.returncode not in (0, 1):
            raise RuntimeError(f"evaluator failed with exit {result.returncode}")
        try:
            report = json.loads(result.stdout)
        except ValueError as exc:
            raise RuntimeError("evaluator returned malformed JSON") from exc
        if any(d["code"] in ("solver", "proof-inconclusive") for d in report["diagnostics"]):
            raise RuntimeError("solver infrastructure failure; refusing to score it as a defect")
        return report, (time.perf_counter() - started) * 1000

    # Validate that every task actually starts broken. Never show these hidden grades
    # to the example-feedback condition.
    prepared = []
    for task in tasks:
        function, bad_body = next(iter(task["body_edits"].items()))
        broken = candidate_source(base, function, bad_body)
        path = output / f"initial-{task['id']}.proof"
        path.write_text(broken)
        grade, _ = evaluate(path, "proof")
        assert grade["status"] == "failed", (task["id"], grade)
        (output / f"initial-{task['id']}.grade.json").write_text(json.dumps(grade, indent=2))
        prepared.append((task["id"], function, broken))

    for repetition in range(args.repetitions):
        for task_index, (task_id, function, broken) in enumerate(prepared):
            modes = ("examples", "proof") if (repetition + task_index) % 2 == 0 else ("proof", "examples")
            for mode in modes:
                trial_id = f"r{repetition}-{task_id}-{mode}"
                directory = output / trial_id
                directory.mkdir()
                candidate = directory / "candidate.proof"
                candidate.write_text(broken)
                initial_feedback, initial_ms = evaluate(candidate, mode)
                (directory / "initial-feedback.json").write_text(json.dumps(initial_feedback, indent=2))
                history = []
                records = []
                current = broken
                visible = initial_feedback
                stopped_on_feedback = False
                for attempt in range(args.attempts):
                    payload = {"instructions": instructions, "target_function": function, "proposal_limit": args.attempts, "proposal_number": attempt + 1, "program": current, "feedback_kind": mode, "feedback": public_feedback(visible, args.feedback_format == "compact"), "previous_proposals": history}
                    prompt = json.dumps(payload, ensure_ascii=False)
                    (directory / f"attempt-{attempt}.prompt.json").write_text(prompt)
                    started = time.perf_counter()
                    measured = None
                    if args.transport == "session":
                        measured = generate(args.opencode, model, prompt, args.timeout)
                        raw = measured["text"]
                        (directory / f"attempt-{attempt}.usage.json").write_text(json.dumps(measured, indent=2))
                    else:
                        response = subprocess.run([args.opencode, "api", "post", "/api/experimental/generate", "--data", json.dumps({"model": model, "prompt": prompt})], text=True, capture_output=True, timeout=args.timeout)
                        if response.returncode != 0:
                            raise RuntimeError(f"model transport failed with exit {response.returncode}; partial evidence retained")
                        raw = json.loads(response.stdout)["data"]["text"]
                    model_ms = (time.perf_counter() - started) * 1000
                    (directory / f"attempt-{attempt}.response.txt").write_text(raw)
                    feedback_ms = 0
                    try:
                        proposal = json.loads(raw)
                        if not isinstance(proposal, dict) or set(proposal) != {"body"}:
                            raise ValueError("response must contain exactly the body field")
                        current = candidate_source(base, function, proposal["body"])
                        candidate.write_text(current)
                        visible, feedback_ms = evaluate(candidate, mode)
                    except (ValueError, TypeError) as exc:
                        visible = {"status": "failed", "diagnostics": [{"code": "proposal-format", "message": str(exc)}]}
                    (directory / f"attempt-{attempt}.feedback.json").write_text(json.dumps(visible, indent=2))
                    history.append({"response": raw, "feedback": public_feedback(visible, args.feedback_format == "compact")})
                    records.append({"attempt": attempt + 1, "prompt_sha256": digest(prompt), "response_sha256": digest(raw), "candidate_sha256": digest(current), "model_ms": model_ms, "feedback_ms": feedback_ms, "visible_status": visible["status"]})
                    records[-1]["usage"] = measured["usage"] if measured else None
                    if visible["status"] == "passed":
                        stopped_on_feedback = True
                        break
                # The model never receives this final hidden result in the example arm.
                grade, grading_ms = evaluate(candidate, "proof")
                (directory / "hidden-grade.json").write_text(json.dumps(grade, indent=2))
                trial = {"id":trial_id,"task":task_id,"repetition":repetition,"feedback":mode,"model":model,"initial_source_sha256":digest(broken),"final_source_sha256":digest(candidate.read_text()),"attempts":len(records),"stopped_on_visible_pass":stopped_on_feedback,"hidden_success":grade["status"] == "passed","initial_feedback_ms":initial_ms,"hidden_grading_ms":grading_ms,"records":records,"usage":None,"cost_usd":None}
                if args.transport == "session":
                    trial["usage"] = sum_usage(records)
                (directory / "trial.json").write_text(json.dumps(trial, indent=2))
                trials.append(trial)
                print(f"{trial_id}: {len(records)} attempts, hidden success={trial['hidden_success']}", flush=True)
                (output / "progress.json").write_text(json.dumps(trials, indent=2))
    summaries = []
    for mode in ("examples", "proof"):
        selected = [t for t in trials if t["feedback"] == mode]
        summaries.append({"feedback":mode,"trials":len(selected),"hidden_successes":sum(t["hidden_success"] for t in selected),"total_attempts":sum(t["attempts"] for t in selected),"false_visible_successes":sum(t["stopped_on_visible_pass"] and not t["hidden_success"] for t in selected),"total_model_ms":sum(r["model_ms"] for t in selected for r in t["records"]),"total_feedback_ms":sum(t["initial_feedback_ms"] + sum(r["feedback_ms"] for r in t["records"]) for t in selected)})
        if args.transport == "session":
            summaries[-1]["usage"] = sum_usage(selected)
    summary = {"schema_version":1,"kind":"actual-bounded-proposal-agent-trials","model":model,"repetitions":args.repetitions,"max_attempts":args.attempts,"per_request_timeout_seconds":args.timeout,"base_sha256":digest(base),"baseline_sha256":digest(protected),"workload_sha256":digest(workload_text),"summaries":summaries,"trials":trials,"limitations":["bounded stateless model-plus-feedback agents, not full coding-agent tools", "three synthetic repair tasks; no general productivity or model ranking claim", "API does not expose usage/cost or deterministic seeds; those are unavailable, not estimated", "provider model alias may evolve; exact requested model and responses are recorded", "host retains all evaluator/baseline/filesystem access; generated bodies are parsed as pure expressions"]}
    summary["transport"] = args.transport
    summary["feedback_format"] = args.feedback_format
    if args.transport == "session":
        summary["schema_version"] = 2
        summary["limitations"][0] = "fresh one-step tool-denied sessions; controller-supplied history, not full coding-agent tools"
        summary["limitations"][2] = "token components reported separately without assuming overlap semantics; zero harness cost is not verified billing; deterministic seeds unavailable"
        summary["transport_profile"] = PROFILE
    (output / "summary.json").write_text(json.dumps(summary, indent=2) + "\n")
    print(json.dumps(summaries, indent=2))


if __name__ == "__main__":
    main()
