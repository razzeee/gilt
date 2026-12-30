import os
from pathlib import Path
import re
import tarfile
import tempfile

from linux_manifest import BOOTSTRAP_SOURCES, check_archive, output, runtime


GLIBC_MIN = "2.44"
TOOLS = set("""
gilt gilt-driver compiler project scan rules tables pure named elf lower baseline samples
response report projects imperative preview editor rebuild modular driver
""".split())
EXTRAS = {"LICENSE", "examples/transfer.gilt", "examples/transfer.contracts.json",
          "examples/eligibility.gilt"}
INPUTS = (EXTRAS | {"VERSION", "bootstrap/capabilities.json", "skills/gilt-standalone/SKILL.md"}
          | set(BOOTSTRAP_SOURCES.values()))
FILES = TOOLS | EXTRAS | (set(BOOTSTRAP_SOURCES) - {"native_strings.c", "native_strings.h"})


def toolchain():
    versions = {tool: output(tool, "--version").splitlines()[0] for tool in ("gcc", "as", "ld")}
    versions["z3"] = output(os.environ.get("GILT_Z3", "z3"), "--version")
    return versions


def measured_runtime(requirements):
    floor = max((item["glibc_min"] for item in requirements),
                key=lambda v: tuple(map(int, v.split("."))))
    return {"glibc_min": GLIBC_MIN, "glibc_required": floor,
            "libraries": sorted({lib for item in requirements for lib in item["libraries"]})}


def check_trial(trial, manifest, version, host):
    root = f"gilt-{version}-{host}"
    if manifest["version"] != version or trial.name != root + ".tar.gz":
        raise ValueError("trial version mismatch")
    entries = manifest["entries"]
    if set(entries) != FILES | {"examples"}:
        raise ValueError("unexpected trial inventory")
    for name, entry in entries.items():
        mode = 0o755 if name in TOOLS or name == "examples" else 0o644
        kind = "directory" if name == "examples" else "file"
        if entry["mode"] != mode or entry["type"] != kind:
            raise ValueError(f"{name}: unexpected trial type or permissions")
        if name in EXTRAS and entry["sha256"] != manifest["inputs"][name]:
            raise ValueError(f"{name}: differs from trial input")
    check_archive(trial, Path(root), entries)
    check_runtime(manifest["runtime"])
    requirements = []
    with tempfile.TemporaryDirectory() as work, tarfile.open(trial, "r:gz") as archive:
        for member in archive:
            name = member.name.partition("/")[2]
            if name in TOOLS:
                tool = Path(work) / name
                tool.write_bytes(archive.extractfile(member).read())
                requirements.append(runtime(tool, host))
    if manifest["runtime"] != measured_runtime(requirements):
        raise ValueError("trial runtime differs from packaged executables")


def host_description():
    return (f"GNU/Linux x86-64, glibc {GLIBC_MIN} or later, /proc/self/exe and /proc/self/fd. "
            "Solver and hash timeouts need pidfd_open.")


def check_runtime(runtime):
    if runtime.get("glibc_min") != GLIBC_MIN:
        raise ValueError(f"expected reviewed glibc minimum {GLIBC_MIN}")
    required = runtime.get("glibc_required")
    if not isinstance(required, str) or not re.fullmatch(r"[0-9]+(?:\.[0-9]+)+", required):
        raise ValueError("expected measured glibc requirement")
    if tuple(map(int, required.split("."))) > tuple(map(int, GLIBC_MIN.split("."))):
        raise ValueError(f"binary requires glibc {required}, above supported minimum {GLIBC_MIN}")
