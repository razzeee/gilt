import argparse
import ctypes
import hashlib
import json
import os
import re
import shutil
import subprocess
import tempfile
from pathlib import Path

from scripts.retirement_platforms import validate_platforms


ROOT = Path(__file__).resolve().parents[1]
MACHINES = {"windows-x86_64": 0x8664, "windows-arm64": 0xAA64}
REQUIREMENTS = {
    "windows-x86_64": ("driver", "echo", "fixed", "dll", "import-library", "header", "client"),
    "windows-arm64": ("driver", "echo", "fixed"),
}
SOURCES = {
    "echo": "fn echo(x: u64) -> u64 ensures result == x; { x }",
    "fixed": "fn fixed(x: u8) -> u8 ensures result == 213; { 213 }",
    "flag": "fn flag(x: bool) -> bool requires x; ensures result; { x }",
}
CASES = {
    "echo": {
        b"0 +18446744073709551615\r\n0 0": (b"18446744073709551615\r\n0\r\n", 0),
        b"0 18446744073709551616": (b"", 4),
        b"0 184467440737095516150": (b"", 4),
        b"0 1x": (b"", 4),
        b"0 -1": (b"", 4),
        b"0": (b"", 4),
        b"1 42": (b"", 4),
    },
    "fixed": {b"0 255": (b"213\r\n", 0), b"0 256": (b"", 4)},
    "flag": {b"": (b"", 0)},
}


def validate_windows(records, revision, artifacts):
    return validate_platforms(records, revision, artifacts, REQUIREMENTS)


def check_result(name, data, result):
    expected = CASES[name][data]
    if (result.stdout, result.returncode) != expected or result.stderr:
        raise ValueError(f"{name} input {data!r}: expected {expected!r}, got {result}")


def require_native(target, process, machine):
    if process != 0 or machine != MACHINES[target]:
        raise ValueError(f"{target} requires matching native Windows without emulation")


def check_host(target):
    if os.name != "nt":
        raise ValueError(f"{target} requires native Windows")
    kernel = ctypes.WinDLL("kernel32", use_last_error=True)
    if hasattr(ctypes.WinDLL("ntdll"), "wine_get_version"):
        raise ValueError("Wine cannot establish native Windows execution")
    process, machine = ctypes.c_ushort(), ctypes.c_ushort()
    if not kernel.IsWow64Process2(
        ctypes.c_void_p(-1), ctypes.byref(process), ctypes.byref(machine)
    ):
        raise ctypes.WinError(ctypes.get_last_error())
    require_native(target, process.value, machine.value)


def check_pe(image, target, dll=False):
    pe = int.from_bytes(image[60:64], "little")
    header = image[pe:pe + 94]
    flags = int.from_bytes(header[22:24], "little")
    if (image[:2] != b"MZ" or header[:4] != b"PE\0\0"
            or int.from_bytes(header[4:6], "little") != MACHINES[target]
            or header[24:26] != b"\x0b\x02" or not flags & 2
            or bool(flags & 0x2000) != dll
            or (not dll and header[92:94] != b"\x03\0")):
        raise ValueError(f"expected {target} PE32+ {'DLL' if dll else 'console'}")


def check_link(exports, imports):
    symbols = [b"gilt_abi_version", b"gilt_v1_flag"]
    names = re.findall(rb"(?im)^[ \t]*\d+\s+[a-f0-9]+\s+[a-f0-9]{8}\s+(\S+)", exports)
    if sorted(names) != symbols:
        raise ValueError(f"unexpected program.dll exports: {names}")
    linked = []
    program = False
    for line in imports.splitlines():
        if line.lower().strip().endswith(b".dll"):
            program = line.lower().strip() == b"program.dll"
        elif program and re.fullmatch(rb"\s*[0-9A-Fa-f]+\s+\w+\s*", line):
            linked.append(line.split()[1])
    if sorted(linked) != symbols:
        raise ValueError(f"unexpected client imports from program.dll: {linked}")


def link_client(directory):
    subprocess.run(
        ["cl.exe", "/nologo", "/std:c11", "/W4", "/WX", "/I.",
         ROOT / "tests/windows_dll/client.c", "program.lib", "/link", "/Brepro"],
        cwd=directory, check=True, stdout=subprocess.PIPE, timeout=60,
    )
    client = directory / "client.exe"
    check_pe(client.read_bytes(), "windows-x86_64")
    exports = subprocess.check_output(
        ["dumpbin.exe", "/exports", "program.dll"], cwd=directory, timeout=10
    )
    imports = subprocess.check_output(
        ["dumpbin.exe", "/imports", "client.exe"], cwd=directory, timeout=10
    )
    check_link(exports, imports)
    return client


def digest(data):
    return hashlib.sha256(data).hexdigest()


def check_build(report, target, name, files, source, baseline):
    if (report["source_proof"]["status"] != "passed"
            or report["source_sha256"] != source or report["baseline_sha256"] != baseline):
        raise ValueError(f"{name}: wrong source, baseline or proof")
    artifacts = report["artifacts"]
    if len(artifacts) != len(files) or {a["path"] for a in artifacts} != files.keys():
        raise ValueError(f"{name}: unexpected artifact inventory")
    abi = "aarch64-windows" if target == "windows-arm64" else "x86_64-windows"
    if name == "flag":
        abi = "x86_64-windows-gilt-v1"
    for artifact in artifacts:
        path = artifact["path"]
        if (artifact["target"] != target or artifact["abi"] != abi
                or artifact["backend"] != ("llvm" if name == "flag" else "direct")
                or artifact["execution"] != "not-run" or not files[path]
                or artifact["sha256"] != digest(files[path])):
            raise ValueError(f"{name}: incorrect {path} metadata or bytes")


def exercise(driver, target, name, work):
    source = work / f"{name}.gilt"
    source.write_bytes(SOURCES[name].encode())
    reviewed = ROOT / f"tests/{name}-reviewed.gilt"
    baseline = digest(reviewed.read_bytes())
    directory = work / name
    flags = ["--backend", "direct"]
    paths = {"program.exe": name}
    if name == "flag":
        flags = ["--emit", "sharedlib", "--backend", "llvm"]
        paths = {"program.dll": "dll", "program.lib": "import-library", "program.h": "header"}
    subprocess.run(
        [driver, "build", source, "--baseline", reviewed, "--target", target,
         *flags, "--out", directory],
        cwd=work, stdout=subprocess.PIPE, check=True, timeout=120,
    )
    files = {path: (directory / path).read_bytes() for path in paths}
    check_build(json.loads((directory / "build.json").read_bytes()), target, name,
                files, digest(SOURCES[name].encode()), baseline)
    hashes = {key: digest(files[path]) for path, key in paths.items()}
    if name == "flag":
        check_pe(files["program.dll"], target, dll=True)
        program = link_client(directory)
        hashes["client"] = digest(program.read_bytes())
    else:
        check_pe(files["program.exe"], target)
        program = directory / "program.exe"
    for data in CASES[name]:
        result = subprocess.run([program], cwd=directory, input=data, capture_output=True, timeout=10)
        check_result(name, data, result)
    return hashes


def revision():
    if subprocess.check_output(["git", "status", "--porcelain"], cwd=ROOT):
        raise ValueError("use a clean checkout")
    return subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=ROOT, text=True).strip()


def run(target, driver, expected):
    check_host(target)
    commit = revision()
    if any(shutil.which(tool) for tool in ("cargo", "rustc")):
        raise ValueError("requires a Rust-free environment")
    image = driver.read_bytes()
    check_pe(image, target)
    if driver.name.lower() != "gilt-driver.exe" or digest(image) != expected:
        raise ValueError("expected the pinned standalone gilt-driver.exe")
    hashes = {"driver": expected}
    with tempfile.TemporaryDirectory() as tmp:
        for name in ("echo", "fixed"):
            hashes.update(exercise(driver, target, name, Path(tmp)))
        if target == "windows-x86_64":
            hashes.update(exercise(driver, target, "flag", Path(tmp)))
    if revision() != commit or digest(driver.read_bytes()) != expected:
        raise ValueError("checkout or driver changed during checks")
    if set(REQUIREMENTS[target]) != hashes.keys():
        raise ValueError("incomplete Windows checks")
    return {
        "schema": "gilt-platform-v1", "target": target, "revision": commit,
        "builder": target, "host": target, "execution": "native", "rust_free": True,
        "checks": {key: {"status": "passed", "sha256": value} for key, value in hashes.items()},
    }


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("target", choices=MACHINES)
    parser.add_argument("driver", type=Path)
    parser.add_argument("driver_sha256")
    args = parser.parse_args()
    try:
        print(json.dumps(run(args.target, args.driver.resolve(), args.driver_sha256)))
    except (OSError, ValueError, KeyError, TypeError, subprocess.SubprocessError) as error:
        parser.error(str(error))


if __name__ == "__main__":
    main()
