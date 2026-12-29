import argparse
from datetime import date
import json
import os
from pathlib import Path
import re
import shutil
import stat
import subprocess
import sys
import tempfile

from linux_manifest import digest
from verify_linux import check_installed

RUN_MODES = ("native", "translated", "emulated")
STEPS = ("install", "offline", "bootstrap")
TRIAL_STEPS = ("previous", "trial", "targets", "sample", "skills", "rebuild", "rollback")


def validate_result(parser, index, run, trial):
    def reject(field, reason):
        parser.error(f"evidence[{index}].{field}: {reason}")

    if not isinstance(run, dict):
        parser.error(f"evidence[{index}]: expected a host result")
    steps = TRIAL_STEPS if trial else STEPS
    if trial:
        if run.get("kind") != "trial" or any(step in run for step in STEPS):
            reject("kind", "expected separate trial evidence")
    elif run.get("kind") == "trial":
        reject("kind", "expected production evidence")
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
        for field in (*steps, "clean"):
            if field in run:
                reject(field, f"{mode} has no execution results")
        return
    if not isinstance(run.get("clean"), bool):
        reject("clean", "expected a boolean")
    allowed = ("passed", "failed")
    for step in steps:
        if run.get(step) not in allowed:
            reject(step, "expected " + " or ".join(allowed))
        if run[step] == "failed":
            allowed = ("skipped",)


def qualifies(candidate, run):
    steps = TRIAL_STEPS if candidate.get("kind") == "trial" else STEPS
    return (
        candidate["host"] == "x86_64-unknown-linux-gnu"
        and all(run.get(key) == value for key, value in candidate.items())
        and run.get("mode") == "native"
        and run.get("clean") is True
        and all(run.get(step) == "passed" for step in steps)
    )


def stage_files(stage):
    files = {}
    if stage.is_symlink() or os.path.lexists(stage / "gilt"):
        raise ValueError(f"{stage}: expected a standalone stage")
    for path in stage.iterdir():
        mode = path.lstat().st_mode
        if not stat.S_ISREG(mode):
            raise ValueError(f"{path}: expected a regular stage file")
        files[path.name] = (mode, digest(path))
    return files


def check_trial(run, archive, verify, work, prefix, env, guidance):
    def invoke(*command):
        return subprocess.check_output(command, cwd=work, env=env)

    def sample(driver, source):
        if invoke(driver, "samples", source).strip() != b"examples passed: 1":
            raise ValueError(f"{driver}: expected one passing example")

    install = [*verify, "--prefix", prefix]
    name = archive.name.removesuffix(".tar.gz")
    previous = prefix / name
    active = prefix / "gilt"
    trial = prefix / ("trial-" + name)
    stage = trial / "stage"
    driver = stage / "gilt-driver"
    source = trial / "unions.gilt"
    project = prefix / "project"
    manifest = Path(f"{archive}.json")
    metadata = json.loads(manifest.read_bytes())

    def snapshot():
        paths = [archive, manifest, Path(f"{manifest}.sig"), previous, project, active,
                 *previous.rglob("*"), *project.rglob("*")]
        state = {}
        for path in paths:
            info = path.lstat()
            content = None
            if stat.S_ISLNK(info.st_mode):
                content = path.readlink()
            elif stat.S_ISREG(info.st_mode):
                content = digest(path)
            state[path] = (info.st_ino, info.st_mode, info.st_ctime_ns, content)
        return state

    step = "previous"
    try:
        expected = guidance.read_bytes()
        if not expected:
            raise ValueError("empty skills guidance")
        invoke(*install)
        invoke(*install, "--activate")
        if active.readlink() != Path(name) / ".gilt-run":
            raise ValueError("unexpected active launcher")
        project.mkdir()
        example = project / "unions.gilt"
        shutil.copyfile(previous / example.name, example)
        (project / "contracts.json").write_bytes(b"{}\n")
        before = snapshot()
        run[step] = "passed"

        step = "trial"
        output = invoke(*install, "--trial")
        if not output.endswith(os.fsencode(driver) + b"\n") or snapshot() != before:
            raise ValueError("unexpected published driver or changed installation")
        original = stage_files(stage)
        run[step] = "passed"

        step = "targets"
        targets = invoke(driver, "build", "--list-targets").splitlines()
        for line in (b"verification available z3", b"native exe c available gcc",
                     b"native exe direct available x86_64-linux"):
            if line not in targets:
                raise ValueError(f"missing trial target: {line.decode()}")
        run[step] = "passed"

        step = "sample"
        sample(driver, source)
        run[step] = "passed"

        step = "skills"
        if invoke(trial / "gilt", "skills") != expected:
            raise ValueError("bundled skills differ from reviewed guidance")
        run[step] = "passed"

        step = "rebuild"
        relocated = stage.rename(work / "relocated")
        rebuilt = work / "rebuilt"
        invoke(relocated / driver.name, "rebuild", rebuilt, "--backend", "c")
        if stage_files(rebuilt) != original or stage_files(relocated) != original:
            raise ValueError("relocated rebuild changed stage files or permissions")
        sample(rebuilt / driver.name, source)
        run[step] = "passed"

        step = "rollback"
        check_installed(trial, metadata["entries"], runner=None, script=None)
        shutil.rmtree(trial)
        shutil.rmtree(relocated)
        shutil.rmtree(rebuilt)
        if snapshot() != before:
            raise ValueError("trial changed the active installation, project or inputs")
        if (invoke(active, "--version").strip() != f"gilt {metadata['version']}".encode()
                or not re.search(rb"\b1 tests passed\b", invoke(active, "samples", example))
                or snapshot() != before):
            raise ValueError("previous compiler failed rollback check")
        run[step] = "passed"
    except (OSError, ValueError, subprocess.CalledProcessError) as error:
        run[step] = "failed"
        print(f"trial {step}: {error}", file=sys.stderr)


def record(args, candidate, archive, verify, work):
    run = dict(candidate, date=date.today().isoformat(), mode=args.run, clean=args.clean,
               **dict.fromkeys(TRIAL_STEPS if args.trial else STEPS, "skipped"))
    prefix = work / "prefix"
    prefix.mkdir(mode=0o700)
    scripts = Path(__file__).resolve().parent
    installed = prefix / archive.name.removesuffix(".tar.gz")
    env = dict(PATH=os.environ["PATH"], HOME=str(work), TMPDIR=str(work), LC_ALL="C")
    if args.trial:
        check_trial(run, archive, verify, work, prefix, env,
                    args.skills or scripts.parent / "skills/gilt/SKILL.md")
    else:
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
    parser.add_argument("--trial", action="store_true", help="qualify the standalone trial")
    parser.add_argument("--skills", type=Path, help="reviewed SKILL.md for a trial run")
    args = parser.parse_args()
    if args.skills and not (args.trial and args.run):
        parser.error("--skills requires --trial and --run")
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
        if args.trial:
            candidate["kind"] = "trial"
        if args.run:
            return record(args, candidate, archive, verify, work)
    records = json.loads(args.evidence.read_bytes())
    if not isinstance(records, list):
        parser.error("expected a list of dated host results")
    for index, run in enumerate(records):
        validate_result(parser, index, run, args.trial)
    hosts = [args.host] if any(qualifies(candidate, run) for run in records) else []
    print(json.dumps(dict(candidate=candidate, evidence=records, qualified_hosts=hosts), indent=2))
    return 0 if hosts else 1


if __name__ == "__main__":
    try:
        sys.exit(main())
    except (OSError, ValueError, subprocess.CalledProcessError) as error:
        raise SystemExit(f"gilt: {error}")
