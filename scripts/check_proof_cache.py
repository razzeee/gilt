import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile
import time


def measure(tool, work, *args):
    memory = work / "rss"
    start = time.monotonic_ns()
    result = subprocess.run(
        ["/usr/bin/time", "-f", "%M", "-o", memory, tool, *args],
        cwd=work, text=True, capture_output=True, timeout=60,
    )
    elapsed = time.monotonic_ns() - start
    if result.returncode:
        raise RuntimeError(f"{args}: {result.stdout}\n{result.stderr}")
    return result.stdout, {"elapsed_ns": elapsed, "peak_rss_kib": int(memory.read_text())}


def compare_pass(tool, work, flags, expected_hits):
    warm, sample = measure(tool, work, "prove", "main.gilt", *flags, "--recheck", "edit.gilt")
    clean, clean_sample = measure(tool, work, "prove", "edit.gilt", *flags)
    report = json.loads(warm)
    reference = json.loads(clean)
    if (report["status"] != "passed" or report["proof_mode"] != "modular" or report["diagnostics"]
            or report["solver_checks"] != 4 or report["cache_hits"] != expected_hits
            or dict(report, cache_hits=0) != reference):
        raise AssertionError(f"warm {warm}, clean {clean}")
    return dict(sample, cache_hits=report["cache_hits"], solver_checks=report["solver_checks"],
                clean=dict(clean_sample, cache_hits=reference["cache_hits"]))


def failures(tool, work, original, reviewed, flags):
    results = {}
    command_hits = {}

    def populate(case, options=flags):
        compare_pass(tool, work, options, 4)
        human = [arg for arg in options if arg != "--json"]
        output, _ = measure(tool, work, "prove", "main.gilt", *human, "--recheck", "edit.gilt")
        hits = [int(n) for n in re.findall(r"^passed: 4 modular checks, (\d+) cache hits$",
                                           output, re.MULTILINE)]
        if hits != [0, 4] or len(output.splitlines()) != 2:
            raise AssertionError((case, output))
        command_hits[case] = hits

    def reject(case, reason, function=None, witness=None, directory=work, target="edit.gilt",
               options=flags, status="failed", code=None, **env):
        def prove(*args):
            return subprocess.run([tool, "prove", *args, *options], cwd=directory,
                                  env=dict(os.environ, **env), text=True, capture_output=True,
                                  timeout=60)

        attempt = prove("main.gilt", "--recheck", "edit.gilt")
        clean = prove(target)
        expected = 1 if status == "failed" else 2
        if (attempt.returncode != expected or clean.returncode != expected or attempt.stderr != clean.stderr
                or json.loads(attempt.stdout) != json.loads(clean.stdout)):
            raise AssertionError((case, attempt, clean))
        report = json.loads(attempt.stdout)
        problem, *remaining = report["diagnostics"]
        if function == "leaf":
            missing = status == "incomplete"
            primary = {"source": target, "function": "leaf", "code": "missing-dependency" if missing else "counterexample"}
            if missing:
                primary.update(start=90, end=91, expression="x",
                               message="missing Z3 executable; set GILT_Z3 or install z3: admission leaf; callers blocked")
            else:
                primary.update(start=77, end=86, expression="result==x", counterexample=witness,
                               message="counterexample: leaf failed during replay; callers blocked")
            blocked = {"source": target, "function": "caller", "code": "dependency-unverified",
                       "message": "`caller` depends on a function whose proof did not pass",
                       "start": 41, "end": 48, "expression": "leaf(x)"}
            functions = [{"name": "leaf", "status": "inconclusive" if missing else "failed"},
                         {"name": "caller", "status": "blocked", "non_vacuity": "not-run",
                          "counterexample_query": "not-run", "counterexample_replayed": False}]
            if (report["proof_mode"] != "modular" or report["functions"] != functions
                    or problem != primary or remaining != [blocked]):
                raise AssertionError((case, report))
        elif remaining:
            raise AssertionError((case, report))
        if (report["status"] != status or reason not in problem["message"]
                or code and problem["code"] != code
                or function and problem["function"] != function
                or problem.get("counterexample") != witness):
            raise AssertionError((case, report))
        results[case] = problem.get("counterexample")

    edit = work / "edit.gilt"
    edit.write_text(original.replace("leaf(x)", "if x==255 {0} else {leaf(x)}"))
    reject("source", "counterexample", "caller", {"x": "255"})
    edit.write_text(original.replace("{ x }", "{ if x==254 {0} else {x} }"))
    reject("dependency", "counterexample", "leaf", {"x": "254"})
    edit.write_text(original)
    populate("repeat")
    populate("reviewed")
    baseline = work / "reviewed.gilt"
    baseline.write_text(reviewed.replace("result==x", "result==0"))
    reject("reviewed", "contract or test changed", target="main.gilt")

    populate("options", ("--modular", "--json"))
    reject("options", "contract or test changed", target="main.gilt")

    baseline.write_text(reviewed)
    populate("tool")
    reject("tool", "missing Z3 executable", "leaf", target="main.gilt", status="incomplete",
           code="missing-dependency", GILT_Z3=str(work / "missing"))

    other = work / "other"
    other.mkdir()
    (other / "main.gilt").write_text(original)
    (other / "reviewed.gilt").write_text(reviewed)
    (other / "edit.gilt").write_text(original.replace("{ x }", "{ if x==253 {0} else {x} }"))
    reject("project", "counterexample", "leaf", {"x": "253"}, other)

    weak = original.replace("leaf(x:u8)->u8 ensures result==x", "leaf(x:u8)->u8 ensures true")
    baseline.write_text("fn caller(x:u8)->u8 ensures result==x; { x } "
                        "fn leaf(x:u8)->u8 ensures true; { x }")
    (work / "main.gilt").write_text(weak)
    edit.write_text(weak)
    inline, _ = measure(tool, work, "prove", "main.gilt", "--baseline", baseline, "--json")
    proof = json.loads(inline)
    if (proof["status"] != "passed" or proof["proof_mode"] != "inline" or proof["diagnostics"]
            or proof["solver_checks"] != 4 or proof["cache_hits"] != 0
            or proof["source_sha256"] != hashlib.sha256(weak.encode()).hexdigest()
            or proof["baseline_sha256"] != hashlib.sha256(baseline.read_bytes()).hexdigest()):
        raise AssertionError(proof)
    reject("modular", "contract-insufficient", "caller", target="main.gilt")

    (work / "main.gilt").write_text(original + " test boundary { caller(255)==255 }")
    edit.write_text(original + " test boundary { caller(255)==0 }")
    reject("example", "boundary", options=("--modular", "--json"))
    return results, command_hits


def check(tool, work):
    reviewed = ("fn caller(x:u8)->u8 ensures result==x; { x } "
                "fn leaf(x:u8)->u8 ensures result==x; { x }")
    (work / "reviewed.gilt").write_text(reviewed)
    original = ("fn caller(x:u8)->u8 ensures result==x; { leaf(x) } "
                "fn leaf(x:u8)->u8 ensures result==x; { x }")
    source = work / "main.gilt"
    source.write_text(original)
    baseline = ("--baseline", "reviewed.gilt")
    _, cold = measure(tool, work, "build", source, *baseline, "--target", "native",
                      "--backend", "direct", "--out", "app")
    evidence = json.loads((work / "app/build.json").read_text())
    if (evidence["source_proof"]["status"] != "passed"
            or evidence["source_sha256"] != hashlib.sha256(original.encode()).hexdigest()
            or evidence["baseline_sha256"] != hashlib.sha256(reviewed.encode()).hexdigest()):
        raise AssertionError(evidence)
    cold["cache_hits"] = evidence["source_proof"].get("cache_hits")
    edits = []
    flags = (*baseline, "--modular", "--json")
    edit = work / "edit.gilt"
    for body in ("x + 0", "x - 0", "x"):
        edit.write_text(original.replace("{ x }", "{ " + body + " }"))
        edits.append(dict(compare_pass(tool, work, flags, 3), body=body))
        edit.replace(source)
    rejected, command_hits = failures(tool, work, original, reviewed, flags)
    return {"cold_build": cold, "rechecks": edits, "failures": rejected,
            "command_hits": command_hits}


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("gilt", type=Path)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as directory:
        print(json.dumps(check(args.gilt.resolve(), Path(directory)), indent=2))
