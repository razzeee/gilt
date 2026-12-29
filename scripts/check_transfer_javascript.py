import argparse
import hashlib
import json
from pathlib import Path
import subprocess


MAX = 18446744073709551615
CASES = [
    ((100, 20, 30, True), (70, 50, True)),
    ((70, 50, 30, False), (70, 50, False)),
    ((100, 20, 0, True), (100, 20, False)),
    ((9, 20, 10, True), (9, 20, False)),
    ((10, MAX, 1, True), (10, MAX, False)),
    ((10, 18446744073709551612, 3, True), (7, MAX, True)),
    ((MAX, 0, MAX, True), (0, MAX, True)),
    (
        (9007199254740994, 9007199254740992, 1, True),
        (9007199254740993, 9007199254740993, True),
    ),
]

HOST = """
import {readFileSync} from 'node:fs';
const bytes = readFileSync(0);
const {transfer} = await import('data:text/javascript;base64,' + bytes.toString('base64'));
const results = JSON.parse(process.argv[1]).map(([sender, recipient, amount, authorized]) => {
    const result = transfer(BigInt(sender), BigInt(recipient), BigInt(amount), authorized);
    if (Reflect.ownKeys(result).length !== 3 ||
        !['sender', 'recipient', 'accepted'].every(key => Object.hasOwn(result, key)) ||
        typeof result.sender !== 'bigint' || typeof result.recipient !== 'bigint' ||
        typeof result.accepted !== 'boolean') throw new TypeError('invalid TransferResult');
    return [String(result.sender), String(result.recipient), result.accepted];
});
console.log(JSON.stringify(results));
"""


def wire(values):
    return [*map(str, values[:-1]), values[-1]]


def main():
    parser = argparse.ArgumentParser(description="Check a gilt runtime JavaScript module in Node.")
    parser.add_argument("artifact", type=Path)
    parser.add_argument("--compiler", choices=("production", "standalone"), default="production")
    args = parser.parse_args()
    report = {
        "artifact": str(args.artifact),
        "entry_point": "transfer",
        "compiler": args.compiler,
        "standalone": {"status": "not-run"},
        "target": "web",
        "backend": "javascript",
        "execution": "failed",
        "cases_checked": 0,
        "cases": [],
        "limits": "Sampled execution only. No source proof or translation validation.",
        "trusted": ["Python checker and expected values", "Node", "declared compiler identity"],
    }
    try:
        module = args.artifact.read_bytes()
        report["artifact_sha256"] = hashlib.sha256(module).hexdigest()
        build = json.loads(args.artifact.with_name("build.json").read_bytes())
        artifacts = [a for a in build["artifacts"] if a["target"] == "web"]
        if (len(artifacts) != 1 or artifacts[0]["path"] != args.artifact.name
                or artifacts[0]["backend"] != "javascript" or artifacts[0]["abi"] != "gilt-js-v2"
                or build["evidence_kind"] != "runtime-checks-only"):
            raise ValueError("unsupported JavaScript runtime layout")
        report["abi"] = artifacts[0]["abi"]
        inputs = [wire(values) for values, _ in CASES]
        run = subprocess.run(
            ["node", "--input-type=module", "-e", HOST, json.dumps(inputs)],
            input=module,
            capture_output=True,
            timeout=10,
        )
        if run.returncode:
            raise ValueError(run.stderr.decode(errors="replace")[-1000:])
        results = json.loads(run.stdout)
        if not isinstance(results, list) or len(results) != len(CASES):
            raise ValueError("Incomplete transfer results")
        for (values, outcome), actual in zip(CASES, results):
            if not isinstance(actual, list) or len(actual) != 3 or type(actual[2]) is not bool:
                raise ValueError("Invalid transfer result")
            expected = wire(outcome)
            case = {"input": wire(values), "expected": expected, "actual": actual}
            report["cases"].append(case)
            for index, field in enumerate(("sender", "recipient", "accepted")):
                if actual[index] != expected[index]:
                    report["counterexample"] = {**case, "field": field}
                    raise ValueError(f"Unexpected transfer.{field}")
            report["cases_checked"] += 1
        if artifacts[0]["sha256"] != report["artifact_sha256"]:
            raise ValueError("JavaScript artifact does not match build.json")
        if args.compiler == "standalone":
            report["execution"] = "unsupported"
            report["error"] = "The standalone compiler cannot export TransferResult. Check the module's origin."
        else:
            report["execution"] = "passed"
    except (KeyError, TypeError, OSError, ValueError, subprocess.TimeoutExpired) as error:
        report["error"] = str(error)
    print(json.dumps(report))
    return int(report["execution"] != "passed")


if __name__ == "__main__":
    raise SystemExit(main())
