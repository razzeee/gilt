import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import stat
import subprocess
import sys

from installed_builds import stage_digest
from linux_default import DRIVERS, parse_json
from linux_manifest import digest

HOST = "x86_64-unknown-linux-gnu"
SCRIPTS = Path(__file__).resolve().parent


def check_revision(revision):
    head = subprocess.check_output(["git", "rev-parse", "--verify", "HEAD"],
                                   cwd=SCRIPTS, text=True).strip()
    if revision != head:
        raise ValueError("candidate revision differs from checkout")


def construction(root, archive, revision):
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
    return dict(host=HOST, revision=revision, archive_sha256=digest(archive),
                manifest_sha256=digest(Path(f"{archive}.json")),
                construction=construction(root, archive, revision))


def installation_digest(stage):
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
    env = dict(PATH=os.environ["PATH"], HOME=str(root), TMPDIR=str(root), LC_ALL="C")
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
    main()
