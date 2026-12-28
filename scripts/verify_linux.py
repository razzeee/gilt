import argparse
import hashlib
import json
from pathlib import Path
import subprocess


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("archive", type=Path)
    parser.add_argument("--allowed-signers", required=True, type=Path)
    parser.add_argument("--revision", required=True)
    parser.add_argument("--host", required=True)
    args = parser.parse_args()
    path = Path(f"{args.archive}.json")
    data = path.read_bytes()
    result = subprocess.run(
        ["ssh-keygen", "-Y", "verify", "-f", args.allowed_signers, "-I", "gilt",
         "-n", "gilt-release", "-s", f"{path}.sig"],
        input=data, stdout=subprocess.DEVNULL,
    )
    if result.returncode:
        raise SystemExit(f"{path}: publisher signature verification failed")
    manifest = json.loads(data)
    if not isinstance(manifest, dict) or manifest.get("name") != "gilt":
        raise SystemExit(f"{path}: expected a gilt manifest")
    if manifest.get("revision") != args.revision:
        raise SystemExit(f"{path}: revision mismatch, expected {args.revision}")
    if manifest.get("host") != args.host:
        raise SystemExit(f"{path}: host mismatch, expected {args.host}")
    with args.archive.open("rb") as stream:
        digest = hashlib.file_digest(stream, "sha256").hexdigest()
    if manifest.get("archive_sha256") != digest:
        raise SystemExit(f"{args.archive}: archive_sha256 mismatch")
    print(f"Verified {args.archive} for {args.host} at {args.revision}: {digest}")


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError) as error:
        raise SystemExit(f"gilt: {error}")
