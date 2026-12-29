"""Publish reviewed transfer runtime artifacts to a new local directory."""

import argparse
import hashlib
import json
from pathlib import Path
import subprocess
import sys
import tempfile
from typing import NamedTuple


class Target(NamedTuple):
    group: str
    artifact: str
    backend: str
    abi: str
    entry: str
    checker: str


TARGETS = {
    "native": Target("native", "libprogram.so", "c", "x86_64-linux-sysv-gilt-v2", "gilt_v2_transfer", "native"),
    "web": Target("modules", "program.mjs", "javascript", "gilt-js-v2", "transfer", "javascript"),
    "wasm": Target("modules", "program.wasm", "wasm", "gilt-wasm-v1", "transfer", "wasm"),
}


def digest(data):
    return hashlib.sha256(data).hexdigest()


def check_target(args, report, target, work):
    spec = TARGETS[target]
    name = spec.artifact
    evidence = report["targets"][target]
    directory = args.input / spec.group
    manifest = (directory / "build.json").read_bytes()
    pin = getattr(args, spec.group + "_sha256")
    if digest(manifest) != pin:
        raise ValueError(f"{spec.group}: missing or mismatched reviewed manifest digest")
    build = json.loads(manifest)
    if (build["source_sha256"] != report["source_sha256"]
            or build["compiler_sha256"] != report["compiler_sha256"]
            or build["evidence_kind"] != "runtime-checks-only"):
        raise ValueError(f"{target}: wrong source, compiler or build kind")
    data = (directory / name).read_bytes()
    identity = dict(target=target, path=name, backend=spec.backend, abi=spec.abi, sha256=digest(data))
    artifacts = [a for a in build["artifacts"] if a["path"] == name]
    if len(artifacts) != 1 or not identity.items() <= artifacts[0].items():
        raise ValueError(f"{target}: {name} does not match the reviewed manifest")
    script = Path(__file__).with_name(f"check_transfer_{spec.checker}.py")
    evidence.update(artifact_sha256=digest(data), manifest_sha256=pin,
                    backend=spec.backend, abi=spec.abi, checker_sha256=digest(script.read_bytes()))
    (work / "build.json").write_bytes(manifest)
    (work / name).write_bytes(data)
    evidence["execution"] = "failed"
    result = subprocess.run([sys.executable, script, work / name], capture_output=True,
                            timeout=args.timeout_ms / 1000)
    sample = json.loads(result.stdout)
    sample["artifact"] = name
    evidence["sample"] = sample
    if (result.returncode or sample["execution"] != "passed"
            or sample["artifact_sha256"] != digest(data) or sample["target"] != target
            or sample["entry_point"] != spec.entry or sample["abi"] != spec.abi
            or sample["cases_checked"] <= 0):
        raise ValueError(f"{target}: {sample.get('error', 'sampled execution failed')}")
    evidence.update(execution="passed", coverage="sampled")
    return name, data


def prove(args, report, work, source):
    policy = Path(__file__).with_name("transfer_policy.gilt").read_bytes()
    report["policy_sha256"] = digest(policy)
    review = work / "review.gilt"
    review.write_bytes(source + policy)
    result = subprocess.run([args.gilt, "prove", review, "--json"],
                            capture_output=True, timeout=args.timeout_ms / 1000)
    proof = report["proof"] = json.loads(result.stdout)
    passed = (not result.returncode and proof["status"] == "passed"
              and proof["source_sha256"] == digest(source + policy)
              and any(f["name"] == "reviewed_transfer" and f["status"] == "verified"
                      for f in proof["functions"]))
    for evidence in report["targets"].values():
        if "source_proof" in evidence["required"]:
            evidence["source_proof"] = "passed" if passed else "failed"
    if not passed:
        raise ValueError(f"transfer source proof failed: {proof['diagnostics']}")


def replay(args, report, work, source):
    if not args.baseline or not args.certificate:
        raise ValueError("certificate_replay requires --baseline and --certificate")
    file = work / "transfer.gilt"
    file.write_bytes(source)
    result = subprocess.run(
        [args.gilt, "obligation", file, "--function", "transfer", "--baseline",
         args.baseline, "--replay", args.certificate, "--json"],
        capture_output=True, timeout=args.timeout_ms / 1000,
    )
    check = report["replay"] = json.loads(result.stdout)
    error = check.get("error", "missing or mismatched replay evidence")
    status = "unsupported" if error.startswith("unsupported") else "failed"
    if (not result.returncode and check["status"] == "replayed"
            and check["certificate_replay"] == "passed" and check["function"] == "transfer"
            and check["source_sha256"] == digest(source)
            and check["compiler_sha256"] == report["compiler_sha256"]
            and check["baseline_sha256"] == digest(args.baseline.read_bytes())
            and check["certificate_sha256"] == digest(args.certificate.read_bytes())):
        status = "passed"
    for evidence in report["targets"].values():
        if "certificate_replay" in evidence["required"]:
            evidence["certificate_replay"] = status
    if status != "passed":
        raise ValueError(f"certificate_replay: {error}")


def release(args, report):
    targets = report["targets"]
    for requirement in args.require:
        target, _, checks = requirement.partition("=")
        required = checks.split(",")
        if (target not in TARGETS or target in targets or "execution" not in required
                or len(required) != len(set(required))
                or set(required) - {"execution", "source_proof", "certificate_replay",
                                    "translation_validation"}):
            raise ValueError(f"unsupported or duplicate requirement: {requirement}")
        targets[target] = dict(required=required, execution="not-run",
                               artifact=TARGETS[target].artifact, entry_point=TARGETS[target].entry,
                               source_proof="not-run", certificate_replay="not-run",
                               translation_validation="not-run")
    checks = {check for item in targets.values() for check in item["required"]}
    if "translation_validation" in checks:
        for item in targets.values():
            if "translation_validation" in item["required"]:
                item["translation_validation"] = "unsupported"
        raise ValueError("translation_validation is unsupported for transfer records")
    if (args.baseline or args.certificate) and "certificate_replay" not in checks:
        raise ValueError("replay inputs require an explicit certificate_replay policy")
    if not 0 <= args.timeout_ms <= 60000:
        raise ValueError("expected --timeout-ms between 0 and 60000")
    report["compiler_sha256"] = digest(args.gilt.read_bytes())
    source = args.source.read_bytes()
    report["source_sha256"] = digest(source)
    with tempfile.TemporaryDirectory(dir=args.out.parent) as temp:
        work = Path(temp)
        files = dict(check_target(args, report, target, work) for target in targets)
        if "source_proof" in checks:
            prove(args, report, work, source)
        if "certificate_replay" in checks:
            replay(args, report, work, source)
        for target, item in targets.items():
            for check in item["required"]:
                if item[check] != "passed":
                    raise ValueError(f"{target}: missing {check}")
        stage = work / "publish"
        stage.mkdir()
        for name, data in files.items():
            (stage / name).write_bytes(data)
        if args.out.exists() or args.out.is_symlink():
            raise ValueError("release output must be a new directory")
        stage.rename(args.out)
    report["status"] = "published"


def human(report):
    print("release:", report["status"])
    print("trusted:", ", ".join(report["trusted"]))
    print("timeout_ms:", report["timeout_ms"])
    for key in ("source_sha256", "compiler_sha256", "policy_sha256"):
        if key in report:
            print(f"{key}: {report[key]}")
    if proof := report.get("proof"):
        print("reviewed_transfer:", proof["status"], proof["solver"], proof["trust"])
    if replay_report := report.get("replay"):
        print("replay:", json.dumps(replay_report))
    for target, evidence in report["targets"].items():
        print(target, evidence["entry_point"], evidence["artifact"])
        for key, value in evidence.items():
            if key not in ("entry_point", "artifact", "sample"):
                print(f"  {key}: {value}")
        if sample := evidence.get("sample"):
            print("  cases_checked:", sample["cases_checked"])
            print("  trusted:", ", ".join(sample["trusted"]))
            if evidence["execution"] == "failed":
                print("  sample:", json.dumps(sample))
    if "error" in report:
        print("error:", report["error"])


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("source", "gilt", "input", "out"):
        parser.add_argument("--" + name, type=Path, required=True)
    parser.add_argument("--require", action="append", required=True, metavar="TARGET=CHECKS")
    parser.add_argument("--native-sha256")
    parser.add_argument("--modules-sha256")
    parser.add_argument("--baseline", type=Path)
    parser.add_argument("--certificate", type=Path)
    parser.add_argument("--timeout-ms", type=int, default=15000)
    output = parser.add_mutually_exclusive_group()
    output.add_argument("--json", action="store_true")
    output.add_argument("--jsonl", action="store_true")
    args = parser.parse_args()
    args.gilt = args.gilt.resolve()
    report = dict(status="blocked", targets={}, timeout_ms=args.timeout_ms,
                  trusted=["reviewed runtime build manifests", "compiler and host", "transfer checkers"])
    try:
        release(args, report)
    except subprocess.TimeoutExpired as error:
        report["error"] = f"{Path(error.cmd[1]).name} timed out after {args.timeout_ms} ms"
    except (OSError, ValueError, KeyError, TypeError) as error:
        report["error"] = str(error)
    if args.json or args.jsonl:
        print(json.dumps(report, indent=2 if args.json else None))
    else:
        human(report)
    return int(report["status"] != "published")


if __name__ == "__main__":
    sys.exit(main())
