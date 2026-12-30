import argparse
import json
import os
from pathlib import Path
import shutil
import stat
import subprocess
import tempfile

from linux_manifest import digest
from trial_inputs import EXTRAS, INPUTS, TOOLS, check_trial, toolchain
from trial_stages import HOST, installation_digest


ROOT = Path(__file__).resolve().parents[1]


def validate(trial):
    raw = Path(f"{trial}.json").read_bytes()
    lock = ROOT / "trial.json"
    if not (ROOT / ".git").exists() and lock.read_bytes() != raw:
        raise ValueError("trial.json differs from binary manifest")
    manifest = json.loads(raw)
    if (manifest["host"] != HOST or manifest["route"] != "c"
            or manifest["archive_sha256"] != digest(trial)
            or set(manifest["inputs"]) != INPUTS):
        raise ValueError("expected matching C trial and inputs")
    for name in sorted(INPUTS):
        path = ROOT / name
        if not stat.S_ISREG(path.lstat().st_mode) or digest(path) != manifest["inputs"][name]:
            raise ValueError(f"{name}: trial input mismatch")
    version = (ROOT / "VERSION").read_text().strip()
    data = json.loads((ROOT / "bootstrap/capabilities.json").read_bytes())
    if manifest["capabilities"] != data:
        raise ValueError("trial capabilities differ from inputs or runtime floor")
    check_trial(trial, manifest, version, HOST)
    if manifest["toolchain"] != toolchain():
        raise ValueError("local toolchain differs from trial manifest")
    return manifest["entries"]


def check_stage(stage, entries, route):
    files = set(entries) - EXTRAS - {"examples", "gilt"}
    if {p.name for p in stage.iterdir()} != files or stat.S_IMODE(stage.stat().st_mode) != 0o700:
        raise ValueError(f"{stage}: unexpected stage files or permissions")
    for name in sorted(files):
        path = stage / name
        mode = 0o700 if name in TOOLS else 0o600
        if stat.S_IMODE(path.lstat().st_mode) != mode:
            raise ValueError(f"{path}: unexpected permissions")
        if (route == "c" or name not in TOOLS) and digest(path) != entries[name]["sha256"]:
            raise ValueError(f"{path}: differs from trial")
        if name.endswith(".in") and digest(path) != digest(ROOT / "bootstrap" / name):
            raise ValueError(f"{path}: stale generated data")
    if digest(stage / "gilt-driver") != entries["gilt"]["sha256"]:
        raise ValueError(f"{stage}: launcher differs from gilt")
    if route == "direct" and digest(stage / "compiler") == entries["compiler"]["sha256"]:
        raise ValueError(f"{stage}: direct route reused the C compiler")
    return installation_digest(stage)


def check_summary(command, work, env, expected, error):
    result = subprocess.run(command, cwd=work, env=env, capture_output=True)
    if result.returncode or result.stdout != (expected + "\n").encode() or result.stderr:
        raise ValueError(f"{error}: expected {expected!r}, got {result}")


def check_transfer(stage, work, env):
    source = work / "transfer.gilt"
    original = (ROOT / "examples/transfer.gilt").read_text()
    source.write_text(original)
    command = [stage / "gilt-driver", "samples", source]
    check_summary(command, work, env, "examples passed: 7", "unexpected transfer results")
    prove = [stage / "gilt-driver", "prove", source, "--baseline", ROOT / "examples/transfer.contracts.json"]
    check_summary(prove, work, env, "passed: 15 solver checks", "incomplete transfer proof")
    source.write_text(original.replace("{ (sender - amount) } else { sender }\n",
                                       "{ sender } else { sender }\n", 1))
    failed = subprocess.run(command, cwd=work, env=env, text=True, capture_output=True)
    if (failed.returncode != 1 or failed.stdout
            or failed.stderr != f"gilt: {source}: test permitted_transfer failed at bytes 1843..1914\n"):
        raise ValueError(f"{stage}: expected a failed permitted_transfer test: {failed}")
    rejected = subprocess.run(prove, cwd=work, env=env, text=True, capture_output=True)
    if (rejected.returncode != 1 or rejected.stdout or "passed:" in rejected.stderr
            or f"gilt: {source}: counterexample: debit at bytes 412..551:" not in rejected.stderr):
        raise ValueError(f"{stage}: expected a debit counterexample: {rejected}")
    print(f"{stage.name}: 15 solver checks and debit counterexample")


def rebuild(work, entries):
    tools = work / "bin"
    tools.mkdir()
    for name in "sh dirname mktemp mkdir rm cp cat sed cmp mv gcc as ld z3 sha256sum".split():
        path = shutil.which(os.environ.get("GILT_Z3", "z3") if name == "z3" else name)
        if not path:
            raise ValueError(f"missing {name}")
        (tools / name).symlink_to(Path(path).absolute())
    env = dict(PATH=str(tools), TMPDIR=str(work), HOME=str(work), LC_ALL="C", TZ="UTC",
               SOURCE_DATE_EPOCH="0")
    seed = work / "seed"
    check_summary(["sh", ROOT / "bootstrap/gilt", "bootstrap", seed], work, env,
                  "passed: 16 solver checks", "incomplete scanner proof")
    check_stage(seed, entries, "c")
    print("gilt sha256:", entries["gilt"]["sha256"])
    relocated = []
    for route in ("c", "direct"):
        if route == "direct":
            for name in ("gcc", "as", "ld"):
                (tools / name).unlink()
        previous = seed
        hashes = []
        for generation in ("first", "second"):
            stage = work / generation
            check_summary([previous / "gilt-driver", "rebuild", stage, "--backend", route],
                          work, dict(env, CC="gcc" if route == "c" else "absent"),
                          "passed: 16 solver checks", "incomplete scanner proof")
            hashes.append(check_stage(stage, entries, route))
            previous = stage
        if hashes[0] != hashes[1]:
            raise ValueError(f"{route}: stage mismatch")
        for generation in ("first", "second"):
            relocated.append((work / generation).rename(work / f"{route}-{generation}"))
        print(f"{route}: identical stages", hashes[0])
    shutil.rmtree(seed)
    for stage in relocated:
        check_transfer(stage, work, env)
        print(f"{stage.name}: transfer passed and faulty debit rejected")


def main():
    parser = argparse.ArgumentParser(description="Rebuild a trusted C trial offline")
    parser.add_argument("trial", type=Path)
    entries = validate(parser.parse_args().trial)
    with tempfile.TemporaryDirectory() as directory:
        rebuild(Path(directory).resolve(), entries)


if __name__ == "__main__":
    try:
        main()
    except (ValueError, KeyError, OSError, subprocess.CalledProcessError) as error:
        raise SystemExit(f"trial rebuild: {error}")
