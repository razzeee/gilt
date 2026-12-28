"""Run sampled transfer checks on program.wasm beside its runtime build.json."""

import argparse
import hashlib
import json
from pathlib import Path
import re
import subprocess


MAX = 18446744073709551615
CASES = [
    ((100, 20, 30, True), (70, 50, True)),
    ((70, 50, 30, False), (70, 50, False)),
    ((100, 20, 0, True), (100, 20, False)),
    ((29, 20, 30, True), (29, 20, False)),
    ((10, MAX, 1, True), (10, MAX, False)),
    ((10, MAX - 3, 3, True), (7, MAX, True)),
    ((MAX, 0, MAX, True), (0, MAX, True)),
    ((MAX, 1, 1, True), (MAX - 1, 2, True)),
]
TIMEOUT = 10

HOST = """
const bytes = require('node:fs').readFileSync(0);
const {transfer} = new WebAssembly.Instance(new WebAssembly.Module(bytes)).exports;
if (typeof transfer !== 'function') process.exit(2);
const i64 = 0x7e, i32 = 0x7f;
const signature = new WebAssembly.Module(Uint8Array.of(
    0, 97, 115, 109, 1, 0, 0, 0,
    1, 11, 1, 0x60, 4, i64, i64, i64, i32, 3, i64, i64, i32,
    2, 5, 1, 0, 0, 0, 0
));
try {
    new WebAssembly.Instance(signature, {'': {'': transfer}});
} catch (error) {
    if (!(error instanceof WebAssembly.LinkError)) throw error;
    process.exit(2);
}
for (const [sender, recipient, amount, authorized] of JSON.parse(process.argv[1])) {
    const [s, r, accepted] = transfer(BigInt(sender), BigInt(recipient), BigInt(amount), +authorized);
    console.log(JSON.stringify([String(BigInt.asUintN(64, s)), String(BigInt.asUintN(64, r)), accepted]));
}
"""


def check(path, report):
    module = path.read_bytes()
    digest = hashlib.sha256(module).hexdigest()
    report["artifact_sha256"] = digest
    build = json.loads(path.with_name("build.json").read_bytes())
    artifacts = [a for a in build["artifacts"] if a["target"] == "wasm"]
    if len(artifacts) != 1 or artifacts[0]["path"] != path.name or artifacts[0]["sha256"] != digest:
        raise ValueError("Wasm artifact does not match build.json")
    if (artifacts[0]["abi"] != "gilt-wasm-v1" or artifacts[0]["backend"] != "wasm"
            or build["evidence_kind"] != "runtime-checks-only"):
        raise ValueError("unsupported Wasm runtime layout")
    report["abi"] = artifacts[0]["abi"]
    for key in ("source_sha256", "compiler_sha256"):
        if not re.fullmatch("[0-9a-f]{64}", build[key]):
            raise ValueError(f"invalid {key}")
        report[key] = build[key]
    report["compiler"] = build["compiler"]
    inputs = [[str(s), str(r), str(a), auth] for (s, r, a, auth), _ in CASES]
    report["inputs"] = inputs
    result = subprocess.run(
        ["node", "-e", HOST, json.dumps(inputs)], input=module,
        capture_output=True, timeout=TIMEOUT,
    )
    if result.returncode == 2:
        raise ValueError("unsupported Wasm transfer layout")
    if result.returncode:
        raise ValueError(result.stderr.decode(errors="replace"))
    results = zip(result.stdout.splitlines(), CASES, strict=True)
    for i, (line, (_, (s, r, accepted))) in enumerate(results):
        actual = json.loads(line)
        expected = [str(s), str(r), int(accepted)]
        report["cases_checked"] += 1
        if actual != expected:
            report.update(input=inputs[i], expected=expected, actual=actual)
            raise ValueError("transfer result mismatch")
    report["execution"] = "passed"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("artifact", type=Path)
    args = parser.parse_args()
    report = {
        "target": "wasm", "entry_point": "transfer", "artifact": str(args.artifact),
        "execution": "failed", "coverage": "sampled", "cases_checked": 0,
        "timeout_seconds": TIMEOUT, "source_proof": "not-run", "replay": "not-run",
        "translation_validation": "not-run", "standalone": "unsupported",
        "standalone_reason": "standalone rejects the TransferResult record declaration",
        "trusted": ["build.json provenance", "Node WebAssembly runtime", "transfer cases and checker"],
    }
    try:
        report["checker_sha256"] = hashlib.sha256(Path(__file__).read_bytes()).hexdigest()
        check(args.artifact, report)
    except (OSError, ValueError, KeyError, TypeError, subprocess.TimeoutExpired) as error:
        report["error"] = str(error)
    print(json.dumps(report))
    return int(report["execution"] != "passed")


if __name__ == "__main__":
    raise SystemExit(main())
