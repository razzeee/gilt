import argparse
from pathlib import Path
import re
import sys


LINUX = {
    "linux-x86_64": ("exe-c", "exe-llvm", "exe-direct", "runtime", "runtime-verified",
                     "runtime-direct", "runtime-direct-verified", "object",
                     "staticlib", "sharedlib", "sharedlib-llvm", "sharedlib-c", "runtime-sharedlib"),
    "linux-arm64": ("exe-direct", "object", "sharedlib"),
}


def validate_linux(records, revision, artifacts):
    return validate_platforms(records, revision, artifacts, LINUX)


def validate_platforms(records, revision, artifacts, requirements):
    if not isinstance(revision, str) or not re.fullmatch("[0-9a-f]{40}", revision):
        return ["Expected a full Git revision"]
    if not requirements or not all(requirements.values()):
        return ["Missing platform requirements"]
    if not isinstance(records, list) or not isinstance(artifacts, dict):
        return ["Expected a list of records and a map of artifact hashes"]
    errors = []
    if artifacts.keys() - requirements.keys():
        errors.append("Unexpected artifact target")
    seen = set()
    for record in records:
        target = record.get("target") if isinstance(record, dict) else None
        if not isinstance(target, str) or target not in requirements:
            errors.append("Unknown or missing platform target")
            continue
        if target in seen:
            errors.append(f"{target}: duplicate native record")
            continue
        seen.add(target)
        expected = dict(schema="gilt-platform-v1", target=target, revision=revision,
                        builder=target, host=target, execution="native", rust_free=True)
        for field, value in expected.items():
            actual = record.get(field)
            if type(actual) is not type(value) or actual != value:
                errors.append(f"{target}: expected {field}={value}")
        if record.keys() - expected.keys() - {"checks"}:
            errors.append(f"{target}: unexpected record fields")
        checks = record.get("checks")
        pins = artifacts.get(target)
        if not isinstance(checks, dict) or not isinstance(pins, dict):
            errors.append(f"{target}: missing consumer results or artifact hashes")
            continue
        if (checks.keys() | pins.keys()).difference(requirements[target]):
            errors.append(f"{target}: unexpected consumer")
        for name in requirements[target]:
            digest = pins.get(name)
            if not isinstance(digest, str) or not re.fullmatch("[0-9a-f]{64}", digest):
                errors.append(f"{target}/{name}: missing or invalid expected SHA-256")
            elif checks.get(name) != {"status": "passed", "sha256": digest}:
                errors.append(f"{target}/{name}: expected passing consumer for SHA-256 {digest}")
    errors.extend(f"{target}: missing native record" for target in requirements if target not in seen)
    return errors


if __name__ == "__main__":
    from linux_default import parse_json

    parser = argparse.ArgumentParser(description="Check Linux consumer records against independent pins")
    parser.add_argument("revision")
    parser.add_argument("artifacts", type=Path)
    parser.add_argument("records", type=Path)
    args = parser.parse_args()
    try:
        errors = validate_linux(parse_json(args.records.read_bytes()), args.revision,
                                parse_json(args.artifacts.read_bytes()))
    except (OSError, ValueError, RecursionError) as error:
        sys.exit(str(error))
    if errors:
        sys.exit("\n".join(errors))
