import argparse
import json
import math
import os
from pathlib import Path
import shutil
import statistics
import subprocess
import sys
import tempfile
import time


ROOT = Path(__file__).resolve().parents[1]
SEARCH = ROOT / "examples/browser-search"


def measure(command, cgroup):
    start = time.monotonic_ns()
    subprocess.run(command, check=True, stdout=subprocess.DEVNULL)
    sample = {"wall_ns": time.monotonic_ns() - start}
    if cgroup:
        group = Path("/proc/self/cgroup").read_text().split("0::/", 1)[1].splitlines()[0]
        peak = Path("/sys/fs/cgroup") / group / "memory.peak"
        sample["group_peak_bytes"] = int(peak.read_text())
    return sample


def run(command, work, profiles, cgroup):
    if cgroup:
        prefix = [
            "systemd-run", "--user", "--wait", "--pipe", "--quiet", "--collect",
            "--same-dir", "-p", "MemoryAccounting=yes",
            "-E", "PATH", "-E", "TMPDIR", "-E", "XDG_CACHE_HOME", "-E", "GILT_PROFILE",
        ]
        for key in ("GILT_Z3", "PROOF_Z3"):
            if key in os.environ:
                prefix.extend(["-E", key])
        result = subprocess.check_output(
            [*prefix, sys.executable, Path(__file__).resolve(), "--measure", *command]
        )
        sample = json.loads(result)
    else:
        sample = measure(command, False)
    if command[0].name in ("gilt", "gilt-web"):
        profile, = profiles.glob("*.json")
        sample["profile"] = json.loads(profile.read_text())
        profile.unlink()
    sample["cache_bytes"] = size(work / "cache")
    return sample


def size(path):
    return sum(p.stat().st_size for p in path.rglob("*") if p.is_file())


def cycles(args, work, output):
    profiles = work / "profiles"
    profiles.mkdir()
    cache = work / "cache"
    cache.mkdir()
    os.environ.update(GILT_PROFILE=str(profiles), TMPDIR=str(work), XDG_CACHE_HOME=str(cache))
    for name in ("check.mjs", "controller.mjs"):
        shutil.copy(SEARCH / name, work)
    source = (SEARCH / "transitions.vts").read_text()
    edited = source.replace("accepted: state.active && ticket === state.epoch",
                            "accepted: ticket === state.epoch && state.active")
    if edited == source:
        raise ValueError("search edit no longer matches")
    policy = work / "policy.mjs"
    native = work / "native"
    proof = args.bin / "gilt"
    lexer = ROOT / "bootstrap/lexer.proof"
    commands = {
        "transfer_proof": [proof, "prove", ROOT / "examples/transfer.proof", "--baseline",
                           ROOT / "examples/transfer.contracts.json"],
        "lexer_test": [proof, "test", lexer],
        "lexer_native": [proof, "native-check", lexer, "--out", native],
        "search_build": [args.bin / "gilt-web", "build", work / "search.vts",
                         SEARCH / "transitions.contracts.json", policy],
        "search_test": [Path("node"), work / "check.mjs"],
    }
    times = {name: [] for name in commands}
    for index in range(args.cycles):
        (work / "search.vts").write_text(edited if index % 2 else source)
        row = {"cycle": index, "edited": bool(index % 2)}
        for name, command in commands.items():
            row[name] = run(command, work, profiles, args.cgroup)
            times[name].append(row[name]["wall_ns"] / 1e6)
        row["artifact_bytes"] = size(native) + policy.stat().st_size
        row["workspace_bytes"] = size(work)
        print(json.dumps(row), file=output, flush=True)
        policy.unlink()
        shutil.rmtree(native)
    for name, values in times.items():
        p95 = sorted(values)[math.ceil(len(values) * 0.95) - 1]
        print(f"{name}: median {statistics.median(values):.2f} ms, p95 {p95:.2f} ms")


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--bin", type=Path, default=ROOT / "target/debug")
    parser.add_argument("--cycles", type=int, default=10)
    parser.add_argument("--cgroup", action="store_true")
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    if args.cycles < 1:
        parser.error("--cycles must be positive")
    args.bin = args.bin.resolve()
    with args.output.open("x") as output, tempfile.TemporaryDirectory() as work:
        cycles(args, Path(work), output)


if __name__ == "__main__":
    if sys.argv[1:2] == ["--measure"]:
        print(json.dumps(measure(sys.argv[2:], True)))
    else:
        main()
