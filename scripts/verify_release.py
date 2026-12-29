import argparse
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile

from linux_manifest import digest
from release_policy import Workflow


def verify(args, work):
    workflow = Workflow(args.publisher, args.repository, args.workflow)
    if workflow.repository.split("/")[0] != workflow.publisher:
        raise ValueError("publisher must own the expected repository")
    if not re.fullmatch("[0-9a-f]{40}", args.revision):
        raise ValueError("expected a full Git revision")
    root = work / "trusted_root.jsonl"
    root.write_bytes(args.root.read_bytes())
    if digest(root) != args.root_sha256:
        raise ValueError("trust root SHA-256 mismatch")
    manifest = work / f"{args.archive.name}.json"
    manifest.write_bytes(Path(f"{args.archive}.json").read_bytes())
    ref = f"refs/tags/v{args.version}"
    identity = f"https://github.com/{args.repository}/{args.workflow}@{ref}"
    result = subprocess.run([
        "gh", "attestation", "verify", manifest.absolute(),
        "--bundle", args.bundle.absolute(), "--custom-trusted-root", root.absolute(),
        "--repo", args.repository, "--cert-identity", identity,
        "--source-digest", args.revision, "--signer-digest", args.revision,
        "--source-ref", ref, "--format", "json",
    ], env=dict(PATH=os.environ["PATH"], HOME=str(work), GH_CONFIG_DIR=str(work),
                GH_NO_UPDATE_NOTIFIER="1"), stdout=subprocess.PIPE, check=True)
    [record] = json.loads(result.stdout)
    verified = record["verificationResult"]
    certificate = verified["signature"]["certificate"]
    if certificate["sourceRepositoryOwnerURI"] != f"https://github.com/{args.publisher}":
        raise ValueError("certificate publisher mismatch")
    subjects = verified["statement"]["subject"]
    files = [args.archive, args.source, manifest, *args.asset]
    digests = {path.name: digest(path) for path in files}
    if len(digests) != len(files) or len(subjects) != len(files):
        raise ValueError("expected one subject per distinct release file")
    for name, sha in digests.items():
        if {"name": name, "digest": {"sha256": sha}} not in subjects:
            raise ValueError(f"{name}: missing or mismatched attested SHA-256")
    metadata = json.loads(manifest.read_bytes())
    expected = dict(name="gilt", route="c", version=args.version, revision=args.revision,
                    host=args.target, archive_sha256=digests[args.archive.name])
    for key, value in expected.items():
        if metadata[key] != value:
            raise ValueError(f"{manifest.name}: expected {key} {value}")
    return digests


def main():
    parser = argparse.ArgumentParser(description="Verify a gilt trial offline before extraction")
    parser.add_argument("archive", type=Path)
    parser.add_argument("source", type=Path)
    parser.add_argument("--asset", action="append", type=Path, default=[])
    parser.add_argument("--bundle", type=Path, required=True)
    parser.add_argument("--root", type=Path, required=True)
    parser.add_argument("--root-sha256", required=True)
    for key in ("publisher", "repository", "workflow", "revision", "version", "target"):
        parser.add_argument("--" + key, required=True)
    args = parser.parse_args()
    try:
        with tempfile.TemporaryDirectory() as work:
            print(json.dumps(verify(args, Path(work)), sort_keys=True))
    except (OSError, ValueError, TypeError, KeyError, subprocess.CalledProcessError) as error:
        raise SystemExit(f"Release verification failed: {error}")


if __name__ == "__main__":
    main()
