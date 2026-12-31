import argparse
import json
from pathlib import Path

from compiler_version import reference_version
import installed_workflows as workflows
from installed_builds import BUILD, OUTPUT, SHARED, Build, native_cases, runtime_failure
from linux_manifest import digest
from linux_notices import strict_json
from release_policy import require_compatibility
from trial_stages import installation_digest


ROOT = Path(__file__).resolve().parents[1]


def record_cases():
    source = (ROOT / "examples/inventory_item.gilt").read_text()
    files = {"item.gilt": " ".join(source.split())}
    expected = "passed; 1 tests passed\nExamples only: no universal verification was performed.\n"
    sample = workflows.Step("samples item.gilt", {}, stdout="examples passed: 1\n",
                            reference=(0, expected, ""), unchanged=True)
    yield "record update and projection", [
        workflows.Step(sample.command, files, stdout=sample.stdout, reference=sample.reference, unchanged=True),
        workflows.Step("fmt item.gilt", {}, written={"item.gilt": source}),
        workflows.Step("fmt item.gilt --check", {}, unchanged=True),
        sample,
    ]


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


def enum_cases():
    source = (ROOT / "examples/inventory-error.gilt").read_text()
    expected = "passed; 2 tests passed\nExamples only: no universal verification was performed.\n"
    sample = workflows.Step("samples error.gilt", {}, stdout="examples passed: 2\n",
                            reference=(0, expected, ""), unchanged=True)
    yield "named cases and inactive division", [
        workflows.Step(sample.command, {"error.gilt": " ".join(source.split())},
                       stdout=sample.stdout, reference=sample.reference, unchanged=True),
        workflows.Step("fmt error.gilt", {}, written={"error.gilt": source}),
        workflows.Step("fmt error.gilt --check", {}, unchanged=True),
        sample,
    ]


def named_checks():
    flag = "enum Flag { Off, On }\nfn same(x:Flag)->Flag ensures result==x; {x}\n"
    yield "named identity", [workflows.check(flag, [("same", "verified", 2, 2)], [])]
    nested = ("enum Flag { Off, On(bool) }\nrecord Box { flag:Flag, open:bool }\n"
              "enum State { Empty, Full(Box) }\n"
              "fn same(x:State)->bool ensures result; {match x { Empty=>true, Full(b)=>b.flag==Off }}\n")
    on = {"case": "On", "payload": None}
    box = {"record": "Box", "fields": {"flag": dict(on, payload=False), "open": False}}
    for name, source, expression, admitted, total, witness in (
            ("named fault", flag.replace("{x}", "{Off}"), "result==x", 2, 2, on),
            ("nested payload", nested, "result", 3, 7, {"case": "Full", "payload": box})):
        start = source.index(expression)
        failure = dict(code="postcondition", message="postcondition of `same` does not hold",
                       counterexample={"x": witness}, start=start, end=start+len(expression))
        yield name, [workflows.check(source, [("same", "failed", admitted, total)], [failure])]
    limit = "record R { p:u16,f:bool } fn id(x:R)->R {x}\n"
    pair = "record Pair { first:u8, second:u8 } fn id(x:Pair)->Pair ensures result==x; {x}\n"
    yield "named pair at limit", [workflows.check(pair, [("id", "verified", 65536, 65536)], [])]
    yield "named limit", [workflows.check(limit, [("id", "inconclusive", 0, 131072)], [
        dict(code="verification-limit", start=41, end=42,
             message="`id` exceeds the 65536-input exhaustive verification limit; use `gilt prove` for symbolic verification")])]


def cases(producer=""):
    valid = "test FILE --json (repaired identity)"
    yield valid, [dict(workflows.file_cases())[valid]]
    exhaustive = dict(workflows.exhaustive_cases())
    for name in ("check FILE --json (byte witnesses)", "check FILE --json (arithmetic)",
                 "vacuous precondition", "exhaustive domain above 65536", "unsupported exhaustive domain"):
        yield name, exhaustive[name][1]
    yield "check Option<u8> identity", list(workflows.optional_byte_cases())
    yield "check Option<bool> identity", list(workflows.optional_bool_cases())
    yield "check Result<bool,bool> identity", list(workflows.result_bool_cases())
    yield from scalar_cases()
    yield "verified Wasm byte", [Build(BUILD + " --target wasm --emit module --out app", SHARED, ("wasm",), "c")]
    yield "runtime modules", [Build("runtime identity.gilt --emit module --out app",
                                    {"identity.gilt": "fn identity(x:u8)->u8 {x}\n"}, ("web", "wasm"), "c")]
    yield from record_cases()
    yield from enum_cases()
    yield from named_checks()
    yield from native_cases()
    reviewed = workflows.reviewed(producer)
    for name in ("check FILE", "test FILE", "unknown edition or CLI version",
                 "conflicting test selectors", "--json with --jsonl", "--cli-version 2 check [PATH]",
                 "--cli-version 2 check [PATH] --json", "--cli-version 2 check [PATH] --jsonl",
                 "check [PATH] --json", "test [PATH] --failed --jsonl",
                 "verify [PATH] --trusted-ref REF --json", "prove FILE --baseline FILE --json",
                 "prove FILE --modular --baseline FILE --json", "build FILE --require-translation-validation",
                 "build FILE --require-replay FILE", "web module javascript", "native exe c", "native exe direct",
                 "runtime FILE --backend c"):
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
        if step.command.startswith("runtime ") and "native" in step.targets:
            if not detail and "results" in row:
                detail = runtime_failure(row["results"], step.runtime_outputs)
            if not detail:
                detail = f"expected a successful runtime build and matching manifest, actual exit {row.get('exit')}"
            return f"{role}: {step.command}: {detail}; files: {step.files}"
        outcome = getattr(step, "outcome", "build")
        code = {"invalid": 1, "fault": 1 if role == "production" else 2}.get(outcome, 0)
        if not code:
            if not detail and row.get("exit") and "results" not in row and row.get("stderr"):
                detail = f"stderr: {row['stderr']!r}"
            output = "0\n1\n" if outcome == "replay" else OUTPUT
            if not detail and outcome in ("translation", "replay"):
                actual = row.get("results", {}).get("native", "")
                for index, (expected, observed) in enumerate(zip(output.splitlines(), actual.splitlines())):
                    if expected != observed:
                        detail = f"input {index}: expected {expected}, actual {observed}"
                        break
            detail = detail or mismatch("results", dict.fromkeys(step.targets, output), row.get("results"))
        if not detail:
            actual = {key: value for key, value in row.items() if key not in ("input", "argv")}
            detail = f"expected reviewed {outcome} manifest and diagnostics, actual {actual}"
    return (f"{role}: {workflows.command_for(step, role)}: expected exit {code}, actual exit {row.get('exit')}; "
            f"{detail or 'exit mismatch'}; files: {step.files}")


def gate_result(step, row):
    report = row["manifest"]
    artifact, = report["artifacts"]
    result = dict(source_sha256=report["source_sha256"], baseline_sha256=report["baseline_sha256"],
                  compiler_sha256=report["compiler_sha256"], translation_validation=report.get("translation_validation"),
                  artifact_translation_validation=artifact["translation_validation"],
                  program_sha256=row["digests"]["program"], output=row["results"]["native"],
                  command=step.command, source_proof=report["source_proof"]["status"])
    if step.outcome == "translation":
        return result | {key: artifact[key] for key in (
            "translation_checker", "translation_timeout_ms", "inputs_checked")}
    return result | {key: report["replay"][key] for key in (
        "certificate_sha256", "checker", "status", "limits")}


def check_record(gates, path):
    if detail := mismatch("gates", gates, strict_json(path.read_bytes())):
        raise ValueError(detail)


def compare(reference, standalone, gates=None):
    inventory = json.loads((ROOT / "bootstrap/capabilities.json").read_text())
    payloads = ("bool", "u8", "i8")
    types = [*payloads, "u16", "i16", *(f"Option<{t}>" for t in payloads),
             *(f"Result<{t},{e}>" for t in payloads for e in payloads)]
    if inventory.get("exhaustive", {}).get("types") != types:
        raise ValueError("Option<u8> or related exhaustive domains changed, review the comparison")
    return compare_cases(reference, standalone, cases(digest(reference)), gates=gates)


def compare_cases(reference, standalone, reviewed, *, gates=None):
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
                if not workflows.matches([row], [step], role):
                    failures.append(failure(role, step, row, role))
                    break
                if gates is not None and getattr(step, "outcome", None) in ("translation", "replay"):
                    gates[role][step.outcome] = gate_result(step, row)
            else:
                if len(rows) != len(steps):
                    failures.append(f"{role}: expected {len(steps)} results, got {len(rows)}")
        if failures:
            raise ValueError(f"{name}: unexpected result\n" + "\n".join(failures))
        shared = all(isinstance(step, workflows.Step) and not step.reference for step in steps)
        if shared and workflows.differences(observations, steps):
            differences.append(name)
        count += len(steps)
    if not count:
        raise ValueError("no reviewed cases")
    return count, tuple(differences)


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("reference", type=Path)
    parser.add_argument("standalone", type=Path)
    evidence = parser.add_mutually_exclusive_group()
    evidence.add_argument("--record-gates", type=Path, metavar="FILE")
    evidence.add_argument("--replay-gates", type=Path, metavar="FILE")
    args = parser.parse_args()
    try:
        version = reference_version(ROOT)
        reference, standalone = args.reference.resolve(), args.standalone.resolve()
        gates = None
        if args.record_gates or args.replay_gates:
            gates = {"reference_sha256": digest(reference), "standalone_sha256": digest(standalone),
                     "stage_sha256": installation_digest(standalone.parent),
                     "production": {}, "installed": {}}
        count, differences = compare(reference, standalone, gates)
        require_compatibility(version, differences)
        if gates is not None:
            for role in ("production", "installed"):
                if gates[role].keys() != {"translation", "replay"}:
                    raise ValueError(f"{role}: missing translation or replay evidence")
            if args.record_gates:
                with args.record_gates.open("x") as output:
                    json.dump(gates, output, indent=2)
            else:
                check_record(gates, args.replay_gates)
        print(json.dumps({"version": version, "cases": count, "differences": differences}))
    except (OSError, ValueError) as error:
        raise SystemExit(str(error))
