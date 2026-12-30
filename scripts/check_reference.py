import argparse
import json
from pathlib import Path

from compiler_version import reference_version
import installed_workflows as workflows
from installed_builds import OUTPUT, runtime_failure
from linux_manifest import digest
from release_policy import require_compatibility


ROOT = Path(__file__).resolve().parents[1]


TAGGED = "unsupported exhaustive domain"


def scalar_cases():
    source = """fn offset(x:int8)->byte ensures convert<int16>(result)==x+128; {
    convert<uint8>(convert<int16>(x)+128)
}
test endpoints {offset(-128)==0 && offset(127)==255 && convert<uint16>(256)==256}
"""
    verified = {"name": "offset", "status": "verified", "admitted_inputs": 256, "total_inputs": 256}
    expected = {"schema_version": 1, "evidence_kind": "exhaustive-verification", "status": "passed",
                "tests_passed": 1, "diagnostics": [], "functions": [verified]}
    yield "signed byte offset", [workflows.Step("test input.gilt --json", {"input.gilt": source}, stdout=expected)]
    faulty = source.replace("convert<int16>(x)+128", "if x==127 {254} else {convert<int16>(x)+128}")
    failure = {"code": "postcondition", "message": "postcondition of `offset` does not hold",
               "start": 32, "end": 61, "counterexample": {"x": 127}}
    failed = expected | {"status": "failed", "functions": [verified | {"status": "failed"}],
                         "tests_passed": 0, "diagnostics": [failure]}
    yield "signed byte offset at 127", [workflows.Step("check input.gilt --json", {"input.gilt": faulty}, 1, failed)]


def cases(producer=""):
    valid = "test FILE --json (repaired identity)"
    yield valid, [dict(workflows.file_cases())[valid]]
    exhaustive = dict(workflows.exhaustive_cases())
    for name in ("check FILE --json (byte witnesses)", "check FILE --json (arithmetic)",
                 "vacuous precondition", "exhaustive domain above 65536", "unsupported exhaustive domain"):
        yield name, exhaustive[name][1]
    yield from scalar_cases()
    reviewed = workflows.reviewed(producer)
    for name in ("check [PATH] --json", "test [PATH] --failed --jsonl",
                 "verify [PATH] --trusted-ref REF --json", "prove FILE --baseline FILE --json",
                 "prove FILE --modular --baseline FILE --json", "build FILE --require-translation-validation",
                 "build FILE --require-replay FILE", "native exe c", "native exe direct", "runtime FILE --backend c"):
        yield name, reviewed[name][1]


def mismatch(path, expected, actual):
    if isinstance(expected, dict) and isinstance(actual, dict) and expected.keys() == actual.keys():
        for key in expected:
            if detail := mismatch(f"{path}.{key}", expected[key], actual[key]):
                return detail
    elif isinstance(expected, list) and isinstance(actual, list) and len(expected) == len(actual):
        for index, value in enumerate(expected):
            if detail := mismatch(f"{path}[{index}]", value, actual[index]):
                return detail
    elif type(expected) is not type(actual) or expected != actual:
        return f"{path}: expected {expected!r}, actual {actual!r}"


def failure(role, step, row, contract):
    detail = row.get("error")
    if isinstance(step, workflows.Step):
        code, stdout, stderr = step.reference if contract == "production" and step.reference else (
            step.code, step.stdout, step.stderr)
        actual = row.get("stdout", "")
        if isinstance(stdout, (dict, list)):
            try:
                actual = json.loads(workflows.comparable_output(step, actual))
            except ValueError:
                pass
        detail = detail or mismatch("stderr", stderr, row.get("stderr"))
        if not detail and callable(stdout) and not stdout(actual):
            detail = f"stdout: expected reviewed proof report, actual {actual!r}"
        elif not callable(stdout):
            detail = detail or mismatch("stdout", stdout, actual)
        if step.unchanged:
            detail = detail or mismatch("unchanged", True, row.get("unchanged"))
        if step.retry is not workflows.Retry.UNCHECKED:
            detail = detail or mismatch("retry", step.retry, row.get("retry"))
    else:
        if step.command.startswith("runtime "):
            if not detail and "results" in row:
                detail = runtime_failure(row["results"])
            if not detail:
                detail = f"expected a successful runtime build and matching manifest, actual exit {row.get('exit')}"
            return f"{role}: {step.command}: {detail}; files: {step.files}"
        outcome = getattr(step, "outcome", "build")
        code = {"invalid": 1, "fault": 1 if role == "production" else 2}.get(outcome, 0)
        if not code:
            output = "0\n1\n" if outcome == "replay" else OUTPUT
            detail = detail or mismatch("results", dict.fromkeys(step.targets, output), row.get("results"))
        if not detail:
            actual = {key: value for key, value in row.items() if key not in ("input", "argv")}
            detail = f"expected reviewed {outcome} manifest and diagnostics, actual {actual}"
    return (f"{role}: {workflows.command_for(step, role)}: expected exit {code}, actual exit {row.get('exit')}; "
            f"{detail or 'exit mismatch'}; files: {step.files}")


def compare(reference, standalone):
    inventory = json.loads((ROOT / "bootstrap/capabilities.json").read_text())
    if inventory["outcomes"].get(TAGGED) != {
            "status": "failed", "function_status": "inconclusive", "exit": 1, "code": "unsupported-domain"
    } or inventory["exhaustive"]["types"] != ["bool", "u8", "i8", "u16", "i16"]:
        raise ValueError("unsupported exhaustive domain: trial limit changed, review the comparison")
    return compare_cases(reference, standalone, cases(digest(reference)))


def compare_cases(reference, standalone, reviewed):
    differences = []
    count = 0
    for name, steps in reviewed:
        if not steps:
            raise ValueError(f"{name}: no reviewed steps")
        observations = {}
        failures = []
        for role, tool in (("production", reference), ("installed", standalone)):
            rows = workflows.observe(tool, steps, role, reference)
            observations[role] = rows
            for step, row in zip(steps, rows):
                contract = "production" if name == TAGGED and row.get("exit") == 0 else role
                if not workflows.matches([row], [step], contract):
                    failures.append(failure(role, step, row, contract))
                    break
            else:
                if len(rows) != len(steps):
                    failures.append(f"{role}: expected {len(steps)} results, got {len(rows)}")
        if failures:
            raise ValueError(f"{name}: unexpected result\n" + "\n".join(failures))
        shared = all(isinstance(step, workflows.Step) and not step.reference for step in steps)
        if (shared or name == TAGGED) and workflows.differences(observations, steps):
            differences.append(name)
        count += len(steps)
    if not count:
        raise ValueError("no reviewed cases")
    return count, tuple(differences)


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("reference", type=Path)
    parser.add_argument("standalone", type=Path)
    args = parser.parse_args()
    try:
        version = reference_version(ROOT)
        count, differences = compare(args.reference.resolve(), args.standalone.resolve())
        require_compatibility(version, differences)
        print(json.dumps({"version": version, "cases": count, "differences": differences}))
    except (OSError, ValueError) as error:
        raise SystemExit(str(error))
