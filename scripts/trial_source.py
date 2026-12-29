import argparse
import gzip
import hashlib
import io
import json
import os
from pathlib import Path
import re
import subprocess
import tarfile

from linux_manifest import GPL3_SHA256, check_archive, digest
from linux_notices import NOTICE_PREFIXES
from package_trial import ROOT, encode
from trial_inputs import INPUTS
from trial_stages import HOST


def sources(trial):
    raw = Path(f"{trial}.json").read_bytes()
    manifest = json.loads(raw)
    revision = manifest["revision"]
    if not re.fullmatch("[0-9a-f]{40}", revision) or raw != encode(manifest):
        raise ValueError("invalid trial manifest")
    if (manifest["route"] != "c" or manifest["host"] != HOST
            or manifest["archive_sha256"] != digest(trial)):
        raise ValueError("expected the matching C trial archive")
    if set(manifest["inputs"]) != INPUTS or manifest["inputs"]["LICENSE"] != GPL3_SHA256:
        raise ValueError("unexpected trial inputs or license")
    git = ["git", "--no-replace-objects"]
    notices = subprocess.check_output([*git, "ls-tree", "-rtz", "--name-only", revision], cwd=ROOT)
    for name in os.fsdecode(notices).split("\0"):
        if name != "LICENSE" and Path(name).name.upper().startswith(NOTICE_PREFIXES):
            raise ValueError(f"{name}: additional notices require review")
    files = {"trial.json": raw, "REBUILD.md": (ROOT / "docs/rebuild-trial.md").read_bytes()}
    for script in ("rebuild_trial", "trial_inputs", "trial_stages", "linux_manifest"):
        name = f"scripts/{script}.py"
        files[name] = (ROOT / name).read_bytes()
    for name in sorted(INPUTS):
        data = subprocess.check_output([*git, "show", f"{revision}:{name}"], cwd=ROOT)
        if hashlib.sha256(data).hexdigest() != manifest["inputs"][name]:
            raise ValueError(f"{name}: differs from trial revision")
        files[name] = data
    version = files["VERSION"].decode().strip()
    binary = f"gilt-{version}-{HOST}"
    if manifest["version"] != version or trial.name != binary + ".tar.gz":
        raise ValueError("trial version mismatch")
    check_archive(trial, Path(binary), manifest["entries"])
    return f"gilt-{version}-source", files


def main():
    parser = argparse.ArgumentParser(description="Archive matching sources for a private C trial")
    parser.add_argument("trial", type=Path)
    parser.add_argument("archive", type=Path)
    args = parser.parse_args()
    if ROOT in args.archive.resolve().parents:
        parser.error("keep private archives outside the checkout")
    root, files = sources(args.trial)
    os.umask(0o077)
    with args.archive.open("xb") as raw, gzip.GzipFile(filename="", fileobj=raw, mode="wb", mtime=0) as gz:
        with tarfile.open(fileobj=gz, mode="w", format=tarfile.USTAR_FORMAT) as tar:
            for name, data in sorted(files.items()):
                entry = tarfile.TarInfo(f"{root}/{name}")
                entry.mode = 0o755 if name == "bootstrap/gilt" else 0o644
                entry.size = len(data)
                tar.addfile(entry, io.BytesIO(data))
    print(digest(args.archive), args.archive.name)


if __name__ == "__main__":
    try:
        main()
    except (ValueError, KeyError, OSError, subprocess.CalledProcessError, tarfile.TarError) as error:
        raise SystemExit(f"trial source: {error}")
