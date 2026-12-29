import argparse
import hashlib
import os
from pathlib import Path
import platform
import shlex
import shutil
import subprocess
import sys
import tempfile


def directories():
    return (("Build", Path(os.environ["CARGO_TARGET_DIR"])),
            ("Temporary", Path(os.environ["TMPDIR"])))


def prepare():
    for name, directory in directories():
        try:
            directory.mkdir(parents=True, exist_ok=True)
            with tempfile.TemporaryFile(dir=directory) as file:
                file.write(bytes(4096))
                file.flush()
                os.fsync(file.fileno())
        except OSError as error:
            raise SystemExit(f"{name}: cannot write to {directory}: {error}") from error
    if os.environ.get("GILT_Z3"):
        try:
            prepare_solver_path()
        except OSError as error:
            raise SystemExit(f"z3: cannot prepare solver link: {error}") from error


def prepare_solver_path():
    solver = shutil.which(os.environ["GILT_Z3"])
    if not solver:
        print(Path(__file__).with_name("missing-solver"))
        return
    path = Path(solver).absolute()
    if shutil.which("z3") == str(path):
        return
    key = hashlib.sha256(os.fsencode(path)).hexdigest()
    directory = Path(os.environ["CARGO_TARGET_DIR"]) / "solvers" / key
    directory.mkdir(parents=True, exist_ok=True)
    link = directory / "z3"
    try:
        link.symlink_to(path)
    except FileExistsError:
        if not link.samefile(path):
            raise SystemExit(f"z3: remove conflicting solver link {link}")
    print(directory)


def probe(command, remedy, source=b"", expected=None):
    try:
        result = subprocess.run(command, input=source, capture_output=True, check=True, timeout=10)
        if expected is None or result.stdout.strip() == expected:
            return True
        detail = f"expected {expected!r}, got {result.stdout.strip()!r}"
    except (OSError, subprocess.SubprocessError) as error:
        stderr = getattr(error, "stderr", None)
        detail = stderr.decode(errors="replace").strip() if stderr else str(error)
    print(f"{shlex.join(map(str, command))}: {detail}; {remedy}")
    return False


def wasm_probe():
    with tempfile.TemporaryDirectory(dir=os.environ["TMPDIR"]) as tmp:
        obj = Path(tmp) / "probe.o"
        module = Path(tmp) / "probe.wasm"
        if not probe(["clang", "--target=wasm32", "-mmultivalue", "-Xclang", "-target-abi",
                      "-Xclang", "experimental-mv", "-std=c11", "-x", "c", "-c", "-", "-o", obj],
                     "install clang with wasm32 multivalue support and check LD_LIBRARY_PATH",
                     b"int answer(void) { return 42; }\n"):
            return False
        if not probe(["wasm-ld", "--no-entry", obj, "-o", module], "install wasm-ld"):
            return False
        if not module.is_file() or not module.read_bytes().startswith(b"\0asm"):
            print("wasm-ld: no Wasm module produced; install wasm-ld")
            return False
        return True


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("profile", choices=["seed", "bootstrap", "test", "reference"],
                        nargs="?", default="seed")
    profile = parser.parse_args().profile
    print(f"Host: {platform.system()} {platform.machine()}")
    required = "gcc as ld sh mktemp mkdir rm cp cat sed cmp mv dirname z3".split()
    if profile == "reference":
        required.extend(["cargo", "rustc", "node"])
    if profile in ("bootstrap", "test"):
        required.extend(["node", "clang", "wasm-ld"])
    if profile == "test":
        required.extend(["git", "gh", "ssh-keygen"])
    optional = ["node", "clang", "wasm-ld", "cvc5", "perf", "valgrind", "heaptrack"]
    tools = {}
    for name in dict.fromkeys(required + optional):
        override = {"z3": "GILT_Z3", "cvc5": "GILT_TEST_CVC5"}.get(name)
        tools[name] = shutil.which(os.environ.get(override, name) if override else name)
        missing = f"missing; install {name} on PATH" if name in required else "optional, missing"
        if name == "z3" and os.environ.get("GILT_Z3"):
            missing = f"cannot run {os.environ['GILT_Z3']}; set GILT_Z3 to a working Z3 executable"
        print(f"{name}: {tools[name] or missing}")
    ok = all(tools[name] for name in required)
    if tools["z3"]:
        ok &= probe(["z3", "-in", "-smt2"], "set GILT_Z3 to a working Z3 executable",
                    b"(check-sat)\n", expected=b"sat")
    if profile == "reference" and tools["gcc"]:
        pcre = subprocess.run(
            [tools["gcc"], "-DPCRE2_CODE_UNIT_WIDTH=8", "-E", "-"],
            input=b"#include <pcre2.h>\n", stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        print("PCRE2 headers:", "found" if not pcre.returncode else "missing")
        ok &= pcre.returncode == 0
    print("Build targets: native, web, wasm")
    wasm = bool(tools["clang"] and tools["wasm-ld"]) and wasm_probe()
    print("Standalone Wasm tools:", "found" if wasm else "missing wasm32 Clang or wasm-ld")
    if profile in ("bootstrap", "test"):
        ok &= probe(["gcc", "--version"], "install GCC and check LD_LIBRARY_PATH")
        ok &= probe(["node", "--version"], "install Node.js")
        ok &= wasm
    if profile == "test":
        ok &= probe(["git", "--version"], "install Git")
        ok &= probe(["gh", "--version"], "install GitHub CLI")
        ok &= probe(["ssh-keygen", "-l", "-f", "-"], "install OpenSSH client tools",
                    b"ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA\n")
    for name, path in directories():
        print(f"{name}: {path}, writable, {shutil.disk_usage(path).free / 2**30:.1f} GiB free")
    return 0 if ok else 1


if __name__ == "__main__":
    if sys.argv[1:] == ["--prepare"]:
        prepare()
        raise SystemExit()
    raise SystemExit(main())
