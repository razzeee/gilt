import os
import sys

if __name__ == "__main__" and not (sys.flags.isolated and sys.flags.no_site):
    os.execv(sys.executable, [sys.executable, "-I", "-S", *sys.argv])

import argparse
import hashlib
import json
from pathlib import Path
import shutil
import stat
import subprocess

HOST = "x86_64-unknown-linux-gnu"
SCRIPTS = Path(__file__).resolve().parent


def check_revision(revision):
    def git(*args):
        return subprocess.check_output(["git", "--no-replace-objects", *args],
                                       cwd=SCRIPTS.parent, text=True)

    head = git("rev-parse", "--verify", "HEAD").strip()
    if revision != head:
        raise ValueError("candidate revision differs from checkout")
    if git("status", "--porcelain", "--untracked-files=no", "--ignore-submodules=none"):
        raise ValueError("candidate requires a clean tracked tree")
    tracked = set()
    offline = ("VERSION", "skills/gilt-standalone/SKILL.md")
    for entry in git("ls-tree", "-rz", head, "--", "scripts", "bootstrap", *offline).split("\0"):
        if not entry:
            continue
        metadata, name = entry.split("\t", 1)
        mode, kind, expected = metadata.split()
        path = SCRIPTS.parent / name
        actual_mode = path.lstat().st_mode
        if kind != "blob" or not stat.S_ISREG(actual_mode):
            raise ValueError(f"expected regular tracked input: {name}")
        data = path.read_bytes()
        actual = hashlib.sha1(f"blob {len(data)}\0".encode() + data).hexdigest()
        if actual != expected or (int(mode, 8) ^ actual_mode) & stat.S_IXUSR:
            raise ValueError(f"candidate input differs from revision: {name}")
        tracked.add(name)
    required = {*offline, "scripts/trial_stages.py", "scripts/trial_comparison.py", "scripts/compare_installed.py",
                "scripts/verify_linux.py", "scripts/linux_manifest.py", "scripts/linux_default.py",
                "scripts/installed_coverage.py", "scripts/installed_builds.py", "scripts/installed_gates.py",
                "scripts/installed_proofs.py", "scripts/installed_workflows.py",
                "bootstrap/compiler.in", "bootstrap/scan.in",
                "bootstrap/byte_classes.in", "bootstrap/operator_pairs.in", "bootstrap/precedence.in"}
    if not required <= tracked:
        raise ValueError(f"missing tracked trial inputs: {sorted(required - tracked)}")
    for path in SCRIPTS.iterdir():
        if path.name != "__pycache__" and f"scripts/{path.name}" not in tracked:
            raise ValueError(f"untracked script input: {path.name}")


def construction(root, archive, revision):
    from linux_default import DRIVERS
    from linux_manifest import digest

    package = root / "inputs" / archive.name
    signers = root / "allowed-signers"
    seed = root / "prefix" / ("trial-" + archive.name.removesuffix(".tar.gz")) / "stage/gilt-driver"
    verify = [sys.executable, str(SCRIPTS / "verify_linux.py"), str(package),
              "--allowed-signers", str(signers), "--revision", revision, "--host", HOST,
              "--prefix", str(root / "prefix"), "--trial"]
    rebuild = {name: [str(seed), "rebuild", f"build-{name}", "--backend", name] for name in DRIVERS}
    return dict(cwd=str(root), verify=verify, rebuild=rebuild, allowed_signers_sha256=digest(signers),
                signature_sha256=digest(Path(f"{archive}.json.sig")))


def inputs(root, archive, revision):
    from linux_manifest import digest

    return dict(host=HOST, revision=revision, archive_sha256=digest(archive),
                manifest_sha256=digest(Path(f"{archive}.json")),
                construction=construction(root, archive, revision))


def installation_digest(stage):
    from linux_manifest import digest

    mode = stage.lstat().st_mode
    if not stat.S_ISDIR(mode):
        raise ValueError(f"expected a stage directory: {stage}")
    entries = [[".", "directory", stat.S_IMODE(mode)]]
    for path in sorted(stage.iterdir(), key=os.fsencode):
        mode = path.lstat().st_mode
        if not stat.S_ISREG(mode):
            raise ValueError(f"expected a regular stage file: {path}")
        entries.append([os.fsencode(path.name).hex(), "file", stat.S_IMODE(mode), digest(path)])
    return hashlib.sha256(json.dumps(entries, separators=(",", ":")).encode()).hexdigest()


def route(name, stage):
    from installed_builds import stage_digest

    driver = stage / "gilt-driver"
    if os.path.lexists(stage / "gilt"):
        raise ValueError(f"unexpected shell in {name} stage")
    installation = installation_digest(stage)
    if driver.resolve(strict=True) != driver or not os.access(driver, os.X_OK):
        raise ValueError(f"invalid {name} stage driver")
    return dict(backend=name, driver=str(driver), installation_sha256=installation,
                stage_sha256=stage_digest(stage))


def build(args):
    check_revision(args.revision)
    from linux_default import DRIVERS, parse_json

    root = args.out.resolve()
    root.mkdir(mode=0o700)
    (root / "prefix").mkdir(mode=0o700)
    (root / "inputs").mkdir(mode=0o700)
    archive = root / "inputs" / args.archive.name
    for suffix in ("", ".json", ".json.sig"):
        shutil.copyfile(f"{args.archive}{suffix}", f"{archive}{suffix}")
    shutil.copyfile(args.allowed_signers, root / "allowed-signers")
    record = inputs(root, archive, args.revision)
    commands = record["construction"]
    env = dict(PATH=os.environ["PATH"], HOME=str(root), TMPDIR=str(root), LC_ALL="C",
               PYTHONPYCACHEPREFIX=os.devnull)
    subprocess.run(commands["verify"], cwd=root, env=env, check=True)
    parse_json(Path(f"{archive}.json").read_bytes())
    stages = {}
    for name in DRIVERS:
        subprocess.run(commands["rebuild"][name], cwd=root, env=env, check=True)
        (root / f"build-{name}").rename(root / name)
        stages[name] = route(name, root / name)
    if len({stage["stage_sha256"] for stage in stages.values()}) != len(DRIVERS):
        raise ValueError("reused stage")
    if inputs(root, archive, args.revision) != record:
        raise ValueError("verified inputs changed during stage construction")
    check_revision(args.revision)
    with (root / "stages.json").open("x") as output:
        json.dump(dict(record, stages=stages), output, indent=2)
        output.write("\n")


def main():
    parser = argparse.ArgumentParser(description="Build relocated stages from a signed Linux archive")
    parser.add_argument("archive", type=Path)
    parser.add_argument("--allowed-signers", required=True, type=Path)
    parser.add_argument("--revision", required=True)
    parser.add_argument("--out", type=Path, required=True)
    try:
        build(parser.parse_args())
    except (OSError, ValueError, subprocess.CalledProcessError) as error:
        parser.error(str(error))


if __name__ == "__main__":
    sys.pycache_prefix = os.devnull
    sys.path.append(str(SCRIPTS))
    main()
