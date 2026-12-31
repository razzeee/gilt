import argparse
import ctypes
import errno
import hashlib
import json
import platform
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

if __package__:
    from .retirement_platforms import validate_platforms
else:
    from retirement_platforms import validate_platforms


ROOT = Path(__file__).resolve().parents[1]
REQUIREMENTS = {"macos-arm64": ("exe", "dylib"), "macos-x86_64": ("exe",)}
STATIC_GAP = "Unresolved static caller requirement: neither Mac target advertises staticlib"


def validate_macos(records, revision, artifacts):
    return validate_platforms(records, revision, artifacts, REQUIREMENTS) + [STATIC_GAP]


def translated_process():
    libc = ctypes.CDLL(None, use_errno=True)
    flag = ctypes.c_int()
    size = ctypes.c_size_t(ctypes.sizeof(flag))
    if libc.sysctlbyname(b"sysctl.proc_translated", ctypes.byref(flag),
                         ctypes.byref(size), None, ctypes.c_size_t(0)):
        if ctypes.get_errno() == errno.ENOENT:
            return 0
        raise OSError("cannot determine Rosetta translation status")
    return flag.value


def execution_mode(target, machine, translated):
    if translated not in (0, 1):
        raise ValueError("unknown translation status")
    if translated or (target == "macos-x86_64" and machine == "arm64"):
        return "translated"
    return "native" if target == f"macos-{machine}" else "cross-build"


def run(command, env):
    subprocess.run(command, cwd=ROOT, env=env, check=True, stdout=sys.stderr, timeout=600)


def check_consumer(out, target, check, env):
    if check not in REQUIREMENTS[target]:
        raise ValueError(f"{target} does not advertise {check}")
    if check == "dylib":
        paths = ("libprogram.dylib", "program.h")
        command = ["/bin/bash", "tests/macos_dylib.sh", out]
        backend = "llvm"
    else:
        paths = ("program",)
        backend = "direct"
        command = (["/bin/bash", "tests/macos_arm64.sh", out] if target == "macos-arm64"
                   else [sys.executable, "tests/macos_x86_64.py", out, "native"])
    artifacts = json.loads((out / "build.json").read_bytes())["artifacts"]
    if sorted(a["path"] for a in artifacts) != sorted(paths):
        raise ValueError(f"expected artifacts: {paths}")
    digests = {}
    for artifact in artifacts:
        name = artifact["path"]
        digest = hashlib.sha256((out / name).read_bytes()).hexdigest()
        if (artifact["sha256"], artifact["target"], artifact["backend"]) != (digest, target, backend):
            raise ValueError(f"{name} does not match the {target} {backend} build")
        digests[name] = digest
    arch = subprocess.check_output(["/usr/bin/lipo", "-archs", out / paths[0]],
                                   env=env, text=True, timeout=15).strip()
    if arch != target.removeprefix("macos-"):
        raise ValueError(f"{paths[0]}: expected a thin {target} image, found {arch}")
    run(command, env)
    return dict(sha256=digests[paths[0]], status="passed")


def build_and_run(work, target, report):
    tools = work / "tools"
    tools.mkdir()
    for name in ("z3", "gcc", "mv", "mktemp", "sed", "dirname", "python3", "clang", "ld64.lld"):
        path = shutil.which(name)
        if path:
            (tools / name).symlink_to(Path(path).absolute())
        elif name == "z3":
            raise FileNotFoundError("missing z3 for the C seed")
    env = dict(PATH=f"{tools}:/usr/bin:/bin:/usr/sbin:/sbin", HOME=str(work),
               TMPDIR=str(work), LC_ALL="C", GITHUB_SHA=report["revision"])
    stage = work / "stage"
    run([ROOT / "bootstrap/gilt", "bootstrap", stage], env)
    driver = stage / "gilt-driver"
    for check in REQUIREMENTS[target]:
        if check == "exe":
            name, backend, emit = "invert", "direct", "exe"
            body = "fn invert(x: u8) -> u8 ensures result + x == 255; { 255 - x }"
        else:
            name, backend, emit = "flag", "llvm", "sharedlib"
            body = "fn flag(x: bool) -> bool requires x; ensures result; { x }"
        source = work / f"{name}.gilt"
        source.write_text(body + "\n")
        baseline = work / f"{name}.json"
        out = work / check
        try:
            run([driver, "baseline", ROOT / f"tests/{name}-reviewed.gilt", "--out", baseline], env)
            run([driver, "build", source, "--baseline", baseline, "--target", target,
                 "--backend", backend, "--emit", emit, "--out", out], env)
            report["checks"][check] = check_consumer(out, target, check, env)
        except (OSError, ValueError, KeyError, TypeError, subprocess.SubprocessError) as error:
            report["blockers"].append(f"{check}: {error}")


def verify_checkout(revision):
    if (subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=ROOT, text=True).strip() != revision
            or subprocess.check_output(["git", "status", "--porcelain"], cwd=ROOT)):
        raise ValueError("the check requires a clean checkout at the selected revision")


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("target", choices=REQUIREMENTS)
    target = parser.parse_args().target
    revision = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=ROOT, text=True).strip()
    builder = f"{platform.system().lower()}-{platform.machine()}"
    report = dict(target=target, revision=revision, builder=builder, checks={},
                  execution="cross-build", blockers=[STATIC_GAP])
    if platform.system() == "Darwin":
        report["builder"] = f"macos-{platform.machine()}"
        try:
            report["execution"] = execution_mode(target, platform.machine(), translated_process())
        except (OSError, ValueError) as error:
            report["execution"] = "unknown"
            report["blockers"].append(str(error))
    if report["execution"] != "native":
        report["blockers"].append(f"requires a native {target} builder and execution host")
    else:
        try:
            verify_checkout(revision)
            with tempfile.TemporaryDirectory() as tmp:
                build_and_run(Path(tmp), target, report)
            verify_checkout(revision)
            if set(report["checks"]) == set(REQUIREMENTS[target]):
                report["record"] = dict(schema="gilt-platform-v1", target=target, revision=revision,
                                        builder=target, host=target, execution="native",
                                        rust_free=True, checks=report["checks"])
        except (OSError, ValueError, subprocess.SubprocessError) as error:
            report["blockers"].append(str(error))
    print(json.dumps(report))
    return 1


if __name__ == "__main__":
    raise SystemExit(main())
