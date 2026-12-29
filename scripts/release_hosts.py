import argparse
from datetime import date
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile

from linux_manifest import digest


def qualifies(candidate, run):
    return (
        candidate["host"] == "x86_64-unknown-linux-gnu"
        and all(run.get(key) == value for key, value in candidate.items())
        and run.get("mode") == "native"
        and run.get("clean") is True
        and all(run.get(step) == "passed" for step in ("install", "offline", "bootstrap"))
    )


def record(args, candidate, archive, verify, work):
    run = dict(candidate, date=date.today().isoformat(), mode=args.run, clean=args.clean,
               install="skipped", offline="skipped", bootstrap="skipped")
    prefix = work / "prefix"
    prefix.mkdir(mode=0o700)
    scripts = Path(__file__).resolve().parent
    installed = prefix / archive.name.removesuffix(".tar.gz")
    env = dict(PATH=os.environ["PATH"], HOME=str(work), TMPDIR=str(work), LC_ALL="C")
    for step, command in (
        ("install", [*verify, "--prefix", prefix]),
        ("offline", [sys.executable, scripts / "check_linux_offline.py", installed]),
        ("bootstrap", ["bash", scripts / "check-linux-archive.sh", "--bootstrap-only", archive]),
    ):
        result = subprocess.run(command, cwd=work, env=env, stdout=sys.stderr)
        if result.returncode:
            run[step] = "failed"
            break
        run[step] = "passed"
    print(json.dumps([run], indent=2))
    return 0 if qualifies(candidate, run) else 1


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("archive", type=Path)
    parser.add_argument("--allowed-signers", required=True, type=Path)
    parser.add_argument("--revision", required=True)
    parser.add_argument("--host", required=True)
    source = parser.add_mutually_exclusive_group(required=True)
    source.add_argument("evidence", type=Path, nargs="?")
    source.add_argument("--run", choices=("native", "translated", "emulated"))
    parser.add_argument("--clean", action="store_true", help="confirm a clean offline host")
    args = parser.parse_args()
    if args.clean and not args.run:
        parser.error("--clean requires --run")
    if not re.fullmatch("[0-9a-f]{40}", args.revision):
        parser.error("expected a full source revision")
    with tempfile.TemporaryDirectory() as temp:
        work = Path(temp).resolve()
        archive = work / args.archive.name
        for suffix in ("", ".json", ".json.sig"):
            shutil.copyfile(f"{args.archive}{suffix}", f"{archive}{suffix}")
        verify = [
            sys.executable, Path(__file__).resolve().with_name("verify_linux.py"), archive,
            "--allowed-signers", args.allowed_signers.resolve(), "--revision", args.revision,
            "--host", args.host,
        ]
        subprocess.run(verify, check=True, stdout=sys.stderr)
        candidate = dict(host=args.host, revision=args.revision, archive_sha256=digest(archive))
        if args.run:
            return record(args, candidate, archive, verify, work)
    records = json.loads(args.evidence.read_bytes())
    if not isinstance(records, list):
        parser.error("expected a list of dated host results")
    for run in records:
        if not isinstance(run, dict) or not isinstance(run.get("date"), str):
            parser.error("expected a dated host result")
        date.fromisoformat(run["date"])
    hosts = [args.host] if any(qualifies(candidate, run) for run in records) else []
    print(json.dumps(dict(candidate=candidate, evidence=records, qualified_hosts=hosts), indent=2))
    return 0 if hosts else 1


if __name__ == "__main__":
    try:
        sys.exit(main())
    except (OSError, ValueError, subprocess.CalledProcessError) as error:
        raise SystemExit(f"gilt: {error}")
