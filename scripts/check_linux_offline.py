import argparse
import json
import os
from pathlib import Path
import re
import shlex
import shutil
import subprocess
import tempfile


CONTRACT = """{
  "schema_version": 1,
  "semantics": "proof-pure-unsigned-v2",
  "functions": {
    "identity": {
      "parameters": [["x", "u8"]],
      "returns": "u8",
      "requires": [],
      "ensures": ["(result == x)"]
    }
  }
}"""
SOURCE = """fn identity(x: u8) -> u8
    ensures (result == x);
{ x }
"""
TOOLS = ("z3", "gcc", "as", "ld", "clang", "node")
LIBC = "libc development files"
BUILDS = {
    "c": ("native", "native", ("--backend", "c"), None, {
        "gcc": ("missing gcc",),
        "as": ("cannot execute 'as'", "No such file or directory"),
        "ld": ("cannot find 'ld'",),
        LIBC: ("stdio.h", "No such file or directory"),
    }),
    "llvm": ("native", "native", ("--backend", "llvm"), None, {
        "clang": ("missing clang",),
        "ld": ("unable to execute command",
               ("No such file or directory", 'Executable "ld" doesn\'t exist!'),
               "linker command failed"),
        LIBC: ("cannot find crti.o:", ("cannot find -lc", "cannot find Scrt1.o:"),
               "linker command failed"),
    }),
    "direct": ("linux-x86_64", "native", ("--backend", "direct"), None, {}),
    "javascript": ("web", "web", (), "mjs", {}),
    "wasm": ("wasm", "wasm", (), "wasm", {}),
}
MODULE_TEST = """
import {readFileSync} from 'node:fs';
const file = process.argv[1];
const module = file.endsWith('.mjs')
    ? await import('./' + file)
    : (await WebAssembly.instantiate(readFileSync(file))).instance.exports;
console.log(String(module.identity(255)));
"""


def check(root, work, missing):
    case = f"without {missing}" if missing else "complete"
    home = work / case
    home.mkdir()
    tools = home / "bin"
    tools.mkdir()
    for tool in TOOLS:
        if tool != missing:
            path = shutil.which(tool)
            if not path:
                raise SystemExit(f"Offline check requires {tool} on PATH")
            executable = Path(path).absolute()
            if missing == LIBC and tool in ("gcc", "clang"):
                sysroot = home / "sysroot"
                sysroot.mkdir(exist_ok=True)
                command = shlex.join([str(executable), f"--sysroot={sysroot}"])
                (tools / tool).write_text(f'#!/bin/sh\nexec {command} "$@"\n')
                (tools / tool).chmod(0o700)
            else:
                (tools / tool).symlink_to(executable)
    env = {"HOME": home, "TMPDIR": home, "PATH": str(tools), "LC_ALL": "C"}
    if "LD_LIBRARY_PATH" in os.environ:
        env["LD_LIBRARY_PATH"] = os.environ["LD_LIBRARY_PATH"]

    def run(*args, status=0, contains=(), stdin="", operation=None):
        result = subprocess.run(args, cwd=work, env=env, input=stdin, text=True,
                                capture_output=True, timeout=30)
        output = result.stdout + result.stderr
        if operation and not re.search(rf"^gilt: {operation}\b", result.stderr, re.M):
            raise SystemExit(f"{case}: missing {operation} diagnostic:\n{output}")

        def matches(required):
            choices = (required,) if isinstance(required, str) else required
            return any(re.search(rf"(?<!\w){re.escape(text)}(?!\w)", output) for text in choices)

        if result.returncode != status or not all(map(matches, contains)):
            raise SystemExit(f"{case}: {args} expected exit {status} and {contains}, "
                             f"got {result.returncode}:\n{output}")
        return result.stdout

    gilt = root / "gilt"
    version = run(gilt, "--version").strip()
    if root.name != version.replace(" ", "-") + "-x86_64-unknown-linux-gnu":
        raise SystemExit(f"{root.name}: unexpected compiler version {version!r}")
    run(gilt, "--help", contains=("gilt prove", "gilt build"))
    run(gilt, "skills", contains=("name: gilt", "ensures"))
    for extension in ("gilt", "proof"):
        sample = f"unions.{extension}"
        run(gilt, "samples", sample, contains=("1 tests passed", "Examples only"))
        good = f"identity.{extension}"
        bad = f"broken.{extension}"
        baseline = ("--baseline", "contracts.json")
        if missing == "z3":
            for source in (good, bad):
                run(gilt, "prove", source, *baseline, status=1,
                    contains=("error[solver]", "cannot start Z3"))
        else:
            run(gilt, "prove", good, *baseline, contains=("identity: verified", "Z3 version"))
            run(gilt, "prove", bad, *baseline, status=1,
                contains=("error[postcondition]", 'counterexample: {"x":255}'))
        for backend, (target, operation, options, module_type, failures) in BUILDS.items():
            out = f"{case}/{backend}-{extension}"
            args = [gilt, "build", good, *baseline, "--target", target, "--out", out, *options]
            if missing == "z3" or missing in failures:
                reasons = ("verification missing z3",) if missing == "z3" else failures[missing]
                unexpected_stdout = run(*args, status=2, operation=operation, contains=reasons)
                if unexpected_stdout:
                    raise SystemExit(f"{case}: unexpected build output: {unexpected_stdout}")
                if os.path.lexists(work / out):
                    raise SystemExit(f"Failed build left {out}")
                continue
            artifacts = json.loads(run(*args))["artifacts"]
            if len(artifacts) != 1 or artifacts[0]["backend"] != backend:
                raise SystemExit(f"{case}: expected {backend}, got {artifacts}")
            if module_type:
                module = f"{out}/program.{module_type}"
                if not (work / module).is_file():
                    raise SystemExit(f"Missing {module}")
                try:
                    answer = run("node", "--input-type=module", "-e", MODULE_TEST, module)
                except FileNotFoundError:
                    if missing != "node":
                        raise
                    continue
                if missing == "node" or answer != "255\n":
                    raise SystemExit(f"Unexpected Node result for {module}: {answer!r}")
            else:
                answer = run(work / out / "program", stdin="0 0\n0 255\n")
                if answer != "0\n255\n":
                    raise SystemExit(f"Wrong result for {out}: {answer!r}")
    return case


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("installation", type=Path)
    root = parser.parse_args().installation.resolve()
    with tempfile.TemporaryDirectory(prefix="gilt offline ") as temp:
        work = Path(temp)
        (work / "contracts.json").write_text(CONTRACT)
        for extension in ("gilt", "proof"):
            shutil.copyfile(root / "unions.gilt", work / f"unions.{extension}")
            (work / f"identity.{extension}").write_text(SOURCE)
            broken = SOURCE.replace("{ x }", "{ if (x == 255) { 0 } else { x } }")
            (work / f"broken.{extension}").write_text(broken)
        for missing in (None, *TOOLS, LIBC):
            original = {p: p.read_bytes() for p in work.rglob("*")
                        if not p.is_symlink() and p.is_file()}
            case = check(root, work, missing)
            for path, data in original.items():
                if path.is_symlink() or path.read_bytes() != data:
                    raise SystemExit(f"Changed previous file: {path}")
            print(f"{case}: passed")


if __name__ == "__main__":
    main()
