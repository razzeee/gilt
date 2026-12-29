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

RUN_MODES = ("native", "translated", "emulated")
STEPS = ("install", "offline", "bootstrap")


def validate_result(parser, index, run):
    def reject(field, reason):
        parser.error(f"evidence[{index}].{field}: {reason}")

    if not isinstance(run, dict):
        parser.error(f"evidence[{index}]: expected a host result")
    host = run.get("host")
    if not isinstance(host, str) or not re.fullmatch(r"[a-zA-Z0-9_]+(?:-[a-zA-Z0-9_.]+){2,}", host):
        reject("host", "expected a host triple")
    mode = run.get("mode")
    if mode not in (*RUN_MODES, "cross-built", "unavailable"):
        reject("mode", "expected native, translated, emulated, cross-built or unavailable")
    try:
        if date.fromisoformat(run.get("date")).isoformat() != run["date"]:
            reject("date", "expected YYYY-MM-DD")
    except (TypeError, ValueError):
        reject("date", "expected YYYY-MM-DD")
    for field, length in (("revision", 40), ("archive_sha256", 64), ("manifest_sha256", 64)):
        if mode in RUN_MODES or field in run:
            value = run.get(field)
            if not isinstance(value, str) or not re.fullmatch(f"[0-9a-f]{{{length}}}", value):
                reject(field, f"expected {length} lowercase hexadecimal digits")
    if mode not in RUN_MODES:
        for field in (*STEPS, "clean"):
            if field in run:
                reject(field, f"{mode} has no execution results")
        return
    if not isinstance(run.get("clean"), bool):
        reject("clean", "expected a boolean")
    allowed = ("passed", "failed")
    for step in STEPS:
        if run.get(step) not in allowed:
            reject(step, "expected " + " or ".join(allowed))
        if run[step] == "failed":
            allowed = ("skipped",)


def qualifies(candidate, run):
    return (
        candidate["host"] == "x86_64-unknown-linux-gnu"
        and all(run.get(key) == value for key, value in candidate.items())
        and run.get("mode") == "native"
        and run.get("clean") is True
        and all(run.get(step) == "passed" for step in STEPS)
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
    source.add_argument("--run", choices=RUN_MODES)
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
        candidate = dict(host=args.host, revision=args.revision, archive_sha256=digest(archive),
                         manifest_sha256=digest(Path(f"{archive}.json")))
        if args.run:
            return record(args, candidate, archive, verify, work)
    records = json.loads(args.evidence.read_bytes())
    if not isinstance(records, list):
        parser.error("expected a list of dated host results")
    for index, run in enumerate(records):
        validate_result(parser, index, run)
    hosts = [args.host] if any(qualifies(candidate, run) for run in records) else []
    print(json.dumps(dict(candidate=candidate, evidence=records, qualified_hosts=hosts), indent=2))
    return 0 if hosts else 1


if __name__ == "__main__":
    try:
        sys.exit(main())
    except (OSError, ValueError, subprocess.CalledProcessError) as error:
        raise SystemExit(f"gilt: {error}")
