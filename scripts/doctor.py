import argparse
import os
from pathlib import Path
import platform
import shutil
import subprocess
import tempfile


def storage(path):
    directory = Path(path).resolve()
    while not directory.exists():
        directory = directory.parent
    with tempfile.TemporaryFile(dir=directory) as probe:
        probe.write(bytes(4096))
        probe.flush()
    return f"writable at {directory}, {shutil.disk_usage(directory).free / 2**30:.1f} GiB free"


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("profile", choices=["seed", "test", "reference"], nargs="?", default="seed")
    profile = parser.parse_args().profile
    print(f"Host: {platform.system()} {platform.machine()}")
    required = "gcc as ld sh mktemp mkdir rm cp cat sed cmp mv dirname z3".split()
    if profile == "reference":
        required.extend(["cargo", "rustc", "node"])
    if profile == "test":
        required.extend(["node", "clang", "wasm-ld"])
    optional = ["node", "clang", "wasm-ld", "cvc5", "perf", "valgrind", "heaptrack"]
    tools = {}
    for name in dict.fromkeys(required + optional):
        override = {"z3": "GILT_Z3", "cvc5": "GILT_TEST_CVC5"}.get(name)
        tools[name] = shutil.which(os.environ.get(override, name) if override else name)
        print(f"{name}: {tools[name] or ('missing' if name in required else 'optional, missing')}")
    ok = all(tools[name] for name in required)
    if profile == "reference" and tools["gcc"]:
        pcre = subprocess.run(
            [tools["gcc"], "-DPCRE2_CODE_UNIT_WIDTH=8", "-E", "-"],
            input=b"#include <pcre2.h>\n", stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        print("PCRE2 headers:", "found" if not pcre.returncode else "missing")
        ok &= pcre.returncode == 0
    wasm = bool(tools["clang"] and tools["wasm-ld"])
    if wasm:
        targets = subprocess.run([tools["clang"], "--print-targets"], capture_output=True)
        wasm = targets.returncode == 0 and b"wasm32" in targets.stdout
    print("Build targets: native, web, wasm")
    print("Standalone Wasm tools:", "found" if wasm else "missing wasm32 Clang or wasm-ld")
    if profile == "test":
        ok &= wasm
    for name, path in (("Build", os.environ["CARGO_TARGET_DIR"]),
                       ("Temporary", os.environ.get("TMPDIR") or tempfile.gettempdir())):
        try:
            if name == "Temporary" and not Path(path).is_dir():
                raise NotADirectoryError(path)
            print(f"{name}: {path}, {storage(path)}")
        except OSError as error:
            print(f"{name}: {error}")
            ok = False
    return 0 if ok else 1


if __name__ == "__main__":
    raise SystemExit(main())
