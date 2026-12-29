import argparse
import json
from pathlib import Path

from compiler_version import reference_version
import installed_workflows as workflows
from release_policy import require_compatibility


ROOT = Path(__file__).resolve().parents[1]


def cases():
    valid = "test FILE --json (repaired identity)"
    yield valid, [dict(workflows.file_cases())[valid]]
    exhaustive = dict(workflows.exhaustive_cases())
    for name in ("check FILE --json (byte witnesses)", "check FILE --json (arithmetic)",
                 "vacuous precondition", "exhaustive domain above 65536", "unsupported exhaustive domain"):
        yield name, exhaustive[name][1]


def compare(reference, standalone):
    outcomes = json.loads((ROOT / "bootstrap/capabilities.json").read_text())["outcomes"]
    if outcomes.get("unsupported exhaustive domain") != {
            "status": "failed", "function_status": "inconclusive", "exit": 1, "code": "unsupported-domain"}:
        raise ValueError("unsupported exhaustive domain: trial limit changed, review the comparison")
    differences = []
    count = 0
    for name, steps in cases():
        observations = {}
        failures = []
        for role, tool in (("production", reference), ("installed", standalone)):
            rows = workflows.observe(tool, steps, role)
            observations[role] = rows
            for step, row in zip(steps, rows, strict=True):
                if not workflows.matches([row], [step], role):
                    failures.append(f"{role}: {step.files}: {row.get('error') or row.get('stdout')}"
                                    f" {row.get('stderr', '')}")
                    break
        if failures:
            raise ValueError(f"{name}: unexpected result\n" + "\n".join(failures))
        if workflows.differences(observations, steps):
            differences.append(name)
        count += len(steps)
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
