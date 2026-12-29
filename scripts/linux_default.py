import argparse
import hashlib
import json
from pathlib import Path
import re
import subprocess

import compare_installed as comparison


ARTIFACTS = ("bootstrap", "check", "clean_trial", "c", "direct")


def unique_fields(pairs):
    fields = dict(pairs)
    if len(fields) != len(pairs):
        raise ValueError("Duplicate JSON field")
    return fields


def artifact_blockers(directory, record, revision, archive_sha256):
    blockers = {}
    for field, expected in (("revision", revision), ("host", "x86_64-unknown-linux-gnu"),
                            ("archive_sha256", archive_sha256)):
        if record.get(field) != expected:
            blockers[field] = f"Expected {expected}"
    results = record.get("results", {})
    if set(results) - set(ARTIFACTS):
        blockers["results"] = "Unexpected release results"
    seen = {}
    for name in ARTIFACTS:
        result = results.get(name, {})
        if result.get("status") != "passed" or set(result) != {"status", "sha256"}:
            blockers[name] = "Missing, failed or skipped result"
            continue
        path = directory / (name + (".json" if name in ("c", "direct") else ".log"))
        try:
            with path.open("rb") as artifact:
                digest = hashlib.file_digest(artifact, "sha256").hexdigest()
                if digest == hashlib.sha256(b"").hexdigest() or result["sha256"] != digest:
                    blockers[name] = "Empty or stale artifact"
        except OSError as error:
            blockers[name] = str(error)
            continue
        if digest in seen:
            blockers[name] = f"Reused artifact from {seen[digest]}"
        seen[digest] = name
    return blockers


def comparison_gaps(report, digest):
    for field, expected in (("production_revision", comparison.REVISION),
                            ("production_sha256", digest), ("input", comparison.SOURCE)):
        if report.get(field) != expected:
            raise ValueError(f"Missing or stale {field}")
    cases, workflows = report["cases"], report["workflows"]
    binaries = {"installed": set(), "production": set()}
    for command, case in cases.items():
        if set(case) != {"status", "installed", "production"} or case["status"] != "passing":
            raise ValueError(f"Failed or incomplete case: {command}")
        for tool in ("installed", "production"):
            row = case[tool]
            if (set(row) != {"argv", "exit", "stdout", "stderr", "matches"}
                    or row["matches"] is not True or type(row["exit"]) is not int
                    or not comparison.matches(row, command, *comparison.CHECKS[command])):
                raise ValueError(f"{tool} failed: {command}")
            binaries[tool].add(row["argv"][0])
    reviewed = comparison.installed_workflows.reviewed(digest)
    for entry, results in workflows.items():
        group, _ = reviewed[entry]
        if set(results) != set(comparison.installed_workflows.tools(group)):
            raise ValueError(f"Incomplete comparison: {entry}")
        for tool, rows in results.items():
            if any("status" in row or "skipped" in row
                   or ("exit" in row and type(row["exit"]) is not int) for row in rows):
                raise ValueError(f"Unexpected result status: {entry} ({tool})")
            binaries[tool].update(row["argv"][0] for row in rows)
    if binaries["production"] & binaries["installed"] or len(binaries["production"]) > 1:
        raise ValueError("Expected one independent production compiler")
    audit = comparison.audit(cases, workflows, digest)
    for field, expected in audit.items():
        if report.get(field) != expected:
            raise ValueError(f"Stale or inconsistent {field}")
    return audit["blocking"]["default_promotion"]


def main():
    parser = argparse.ArgumentParser(description="List blockers for the GNU/Linux x86-64 default")
    parser.add_argument("directory", type=Path)
    parser.add_argument("--sha256", required=True, help="trusted pinned production binary digest")
    parser.add_argument("--archive-sha256", help="verified release archive digest")
    parser.add_argument("--record-sha256", help="independently trusted digest of results.json")
    args = parser.parse_args()
    for digest in (args.sha256, args.archive_sha256, args.record_sha256):
        if digest is not None and not re.fullmatch("[0-9a-f]{64}", digest):
            parser.error("expected a SHA-256 digest")
    revision = subprocess.check_output(
        ["git", "rev-parse", "--verify", "HEAD"], cwd=Path(__file__).resolve().parent,
        text=True).strip()
    blockers = {
        "inventory_review": "Review production commands, targets and rejections at the release revision",
        "performance": "Maintainer review of cold builds and repeated edits required",
        "dependencies": "Maintainer review of external dependencies required",
        "rollback": "Maintainer review of restoring the previous compiler required",
    }
    if revision != comparison.REVISION:
        blockers["revision"] = "Pinned inventory differs from the release revision"
    try:
        if not args.archive_sha256 or not args.record_sha256:
            raise ValueError("Missing trusted release archive or results digest")
        raw = (args.directory / "results.json").read_bytes()
        if hashlib.sha256(raw).hexdigest() != args.record_sha256:
            raise ValueError("Stale results.json")
        record = json.loads(raw, object_pairs_hook=unique_fields)
        blockers.update(artifact_blockers(args.directory, record, revision, args.archive_sha256))
    except (OSError, ValueError, TypeError, AttributeError) as error:
        blockers.update(dict.fromkeys(ARTIFACTS, str(error)))
    comparisons = {}
    for backend in ("c", "direct"):
        try:
            report = json.loads((args.directory / f"{backend}.json").read_bytes(),
                                object_pairs_hook=unique_fields)
            gaps = comparison_gaps(report, args.sha256)
            if gaps:
                comparisons[backend] = gaps
        except (OSError, ValueError, KeyError, TypeError, IndexError, AttributeError) as error:
            comparisons[backend] = f"Invalid comparison: {error}"
    if comparisons:
        blockers["comparisons"] = comparisons
    print(json.dumps({"decision": "NO SWITCH", "release_revision": revision,
                      "inventory_revision": comparison.REVISION, "blockers": blockers}, indent=2))
    return 1


if __name__ == "__main__":
    raise SystemExit(main())
