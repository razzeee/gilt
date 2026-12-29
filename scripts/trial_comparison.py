import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys

import compare_installed as comparison
import trial_stages
from linux_default import DRIVERS, comparison_gaps, parse_json
from linux_manifest import digest


def candidate(archive, revision, receipt, receipt_sha256):
    trial_stages.check_revision(revision)
    raw = receipt.read_bytes()
    if hashlib.sha256(raw).hexdigest() != receipt_sha256:
        raise ValueError("stage receipt SHA-256 mismatch")
    record = parse_json(raw)
    manifest_raw = Path(f"{archive}.json").read_bytes()
    if hashlib.sha256(manifest_raw).hexdigest() != record["manifest_sha256"]:
        raise ValueError("candidate manifest SHA-256 mismatch")
    manifest = parse_json(manifest_raw)
    identity = dict(host=trial_stages.HOST, revision=revision, archive_sha256=digest(archive))
    for key, expected in identity.items():
        if manifest[key] != expected or record[key] != expected:
            raise ValueError(f"candidate {key} mismatch")
    root = receipt.resolve(strict=True).parent
    if (set(record) != {*identity, "manifest_sha256", "construction", "stages"}
            or record["construction"] != trial_stages.construction(root, archive, revision)):
        raise ValueError("missing or inconsistent stage construction")
    stages = record["stages"]
    if set(stages) != set(DRIVERS):
        raise ValueError("expected c and direct stages")
    seen = set()
    for name in DRIVERS:
        route = stages[name]
        actual = trial_stages.route(name, root / name)
        if actual != route or actual["stage_sha256"] in seen:
            raise ValueError(f"stale or reused {name} stage")
        seen.add(actual["stage_sha256"])
    return record


def report_result(path, route, reference, status, previous_sha256):
    raw = path.read_bytes()
    report = parse_json(raw)
    pin = comparison.PRODUCTION_SHA256
    if (set(report["cases"]) != set(comparison.CHECKS)
            or set(report["workflows"]) != set(comparison.installed_workflows.reviewed(pin))
            or any(case["production"]["argv"][0] != str(reference) for case in report["cases"].values())):
        raise ValueError(f"incomplete comparison or wrong production path: {path}")
    gaps = comparison_gaps(report, pin, route)
    bootstrap = report["workflows"]["bootstrap STAGE OUTPUT"]["installed"]
    if bootstrap[0]["input"]["previous_sha256"] != previous_sha256:
        raise ValueError(f"wrong previous compiler: {path}")
    if status != int(bool(gaps["shell_retirement"])):
        raise ValueError(f"unexpected comparison exit {status}: {path}")
    return dict(route, shell_absent=True, sha256=hashlib.sha256(raw).hexdigest(),
                status="failed" if status else "passed", blocking=gaps)


def collect(args):
    previous = Path(os.environ.get("GILT_PREVIOUS_COMPILER", ""))
    if not previous.is_file() or not os.access(previous, os.R_OK | os.X_OK):
        raise ValueError("set GILT_PREVIOUS_COMPILER to the previous stage's readable compiler executable")
    previous_sha256 = digest(previous)
    reference = args.reference.resolve(strict=True)

    def check_inputs():
        if digest(previous) != previous_sha256:
            raise ValueError("GILT_PREVIOUS_COMPILER changed during comparison")
        if args.sha256 != comparison.PRODUCTION_SHA256 or digest(reference) != args.sha256:
            raise ValueError("production SHA-256 mismatch")
        return candidate(args.archive, args.revision, args.receipt, args.receipt_sha256)

    record = check_inputs()
    subprocess.run([sys.executable, trial_stages.SCRIPTS / "verify_linux.py", args.archive,
                    "--allowed-signers", args.receipt.resolve().parent / "allowed-signers",
                    "--revision", args.revision, "--host", trial_stages.HOST], check=True)
    args.out.mkdir(mode=0o700)
    exits = {}
    for name in DRIVERS:
        command = [sys.executable, comparison.__file__, reference, record["stages"][name]["driver"],
                   "--sha256", args.sha256, "--builds", "--require", "shell_retirement",
                   "--out", args.out / f"{name}.json"]
        exits[name] = subprocess.run(command).returncode
        check_inputs()
    results = {name: report_result(args.out / f"{name}.json", record["stages"][name],
                                   reference, exits[name], previous_sha256)
               for name in DRIVERS}
    summary = dict(host=record["host"], revision=args.revision, archive_sha256=record["archive_sha256"],
                   manifest_sha256=record["manifest_sha256"], receipt_sha256=args.receipt_sha256,
                   production_revision=comparison.REVISION, production_sha256=args.sha256,
                   reference=str(reference), previous_sha256=previous_sha256, results=results)
    with (args.out / "comparisons.json").open("x") as output:
        json.dump(summary, output, indent=2)
        output.write("\n")
    return int(any(exits.values()))


def main():
    parser = argparse.ArgumentParser(description="Compare both installed trial stages with pinned production")
    parser.add_argument("archive", type=Path)
    parser.add_argument("--reference", type=Path, required=True)
    parser.add_argument("--sha256", required=True, help="trusted production SHA-256")
    parser.add_argument("--revision", required=True, help="full candidate commit")
    parser.add_argument("--receipt", required=True, type=Path)
    parser.add_argument("--receipt-sha256", required=True, help="trusted stage construction receipt digest")
    parser.add_argument("--out", type=Path, required=True, help="new report directory")
    try:
        return collect(parser.parse_args())
    except (OSError, ValueError, KeyError, TypeError, IndexError, AttributeError,
            RecursionError, subprocess.CalledProcessError) as error:
        parser.error(str(error))


if __name__ == "__main__":
    raise SystemExit(main())
