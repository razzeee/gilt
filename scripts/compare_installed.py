import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import tempfile


REVISION = "3ba8704bca6c9e6160d8b2c20406d68f8b2422aa"
BUILD = ("--target TARGET", "--out DIR", "--backend BACKEND", "--emit KIND",
         "--require-translation-validation", "--translation-timeout-ms N",
         "--require-replay FILE", "--replay-timeout-ms N")
PROJECT = {
    "init [PATH]": (),
    "explain CODE": (),
    "check [PATH]": (),
    "exhaustive [PATH]": (),
    "test [PATH]": ("--list", "--filter TEXT", "--exact ID", "--failed", "--show-output"),
    "bench [PATH]": ("--list", "--filter TEXT", "--exact ID", "--target interpreter",
                     "--target native", "--target wasm", "--samples N", "--save FILE",
                     "--compare FILE"),
    "fmt [PATH]": ("--check", "--diff"),
    "lint [PATH]": ("--deny-warnings", "--deny-comments", "--deny-implementation-comments",
                    "--changed-since REF", "--reviewed-comments REF"),
    "verify [PATH]": ("--changed-since REF", "--reviewed-comments REF",
                      "--trusted-ref REF", "--modular"),
    "doc [PATH]": (),
    "induction FILE": (),
}
VERSIONED = {
    "check": (), "prove": (), "exhaustive": (),
    "test": ("--filter TEXT", "--exact ID", "--examples FILE"),
    "build": ("--baseline FILE", *BUILD),
    "verify": ("--trusted-ref REF", "--allow-compatible", *BUILD),
}
COMMANDS = {
    "--help": (), "--version": (), "-V": (), "help": ("COMMAND", "--json", "COMMAND --json"),
    "skills": (), "lsp (JSON-RPC)": (), "workspace MANIFEST (JSONL)": (),
    "check FILE": ("--json", "--edition 1 --json"),
    "test FILE": ("--json",), "samples FILE": ("--json",), "bench FILE": ("--json",),
    "fmt FILE": ("--check",),
    "lint FILE": ("--json", "--deny-comments", "--deny-implementation-comments",
                  "--changed-since REF", "--"),
    "prove FILE": ("--baseline FILE", "--emit DIR", "--modular", "--json"),
    "baseline FILE": ("--out FILE", "--pin-dependencies", "--modular", "--json"),
    "preview FILE (JSON)": ("--function NAME", "--baseline FILE", "--expect SHA256",
                            "--body EXPR", "--prove", "--no-replay", "--json"),
    "contract-alternatives FILE": ("--examples FILE", "--json"),
    "contract-compare OLD NEW": ("--function NAME", "--json"),
    "contract-quality FILE": ("--strict", "--json"),
    "chunk BASE CANDIDATE": ("--baseline FILE", "--out FILE", "--modular", "--json"),
    "merge BASE CHUNK...": ("--baseline FILE", "--out FILE", "--modular", "--json"),
    "bench-workflow MANIFEST": ("--out FILE", "--rounds N", "--json"),
    "native-check FILE (JSON)": ("--out DIR",),
    "validate-translation SOURCE EXECUTABLE (JSON)": (),
    "store DIR init SENDER RECIPIENT (JSON)": (), "store DIR read (JSON)": (),
    "store DIR transfer ID AMOUNT BOOL (JSON)": (),
    "audit FILE (JSON)": (), "history FILE": ("--json", "--jsonl"),
    "obligation FILE": ("--function NAME", "--baseline FILE", "--out FILE",
                        "--check FILE", "--generate FILE", "--replay FILE", "--json"),
    "build --list-targets": (),
    "build FILE": ("--baseline FILE", "--view FILE", "--target TARGET ...", *BUILD),
    "runtime FILE": ("--verify (JSON)", "--baseline FILE", "--backend c", "--backend direct",
                     "--out DIR", "--emit sharedlib", "--emit module"),
}
TARGETS = (
    "native exe c", "native exe llvm", "native exe direct", "native object direct",
    "native staticlib direct", "native sharedlib direct", "linux-x86_64 alias native",
    "linux-arm64 exe direct", "linux-arm64 object direct", "linux-arm64 sharedlib direct",
    "macos-arm64 exe direct", "macos-x86_64 exe direct", "windows-x86_64 exe direct",
    "windows-arm64 exe direct", "windows-x86_64 sharedlib llvm", "macos-arm64 sharedlib llvm",
    "web module javascript", "wasm module wasm", "all", "all --emit exe", "all --emit module",
    "all --emit object", "all --emit sharedlib", "all --emit staticlib",
)
REJECTIONS = (
    "native module", "linux-x86_64 module", "linux-arm64 module", "macos-arm64 module",
    "macos-x86_64 module", "windows-x86_64 module", "windows-arm64 module", "web exe",
    "wasm exe", "web or wasm with explicit backend", "unsupported target/emit/backend tuple",
    "--target both", "--view without scalar web", "file build without baseline",
    "existing output", "repeated option except repeatable targets and preview bodies",
    "timeout without required check", "unsupported or incomplete required translation",
    "stale or invalid replay", "multi-file replay", "changed protected input",
    "protected verify without trusted ref", "protected build without output or required check",
    "protected build with compatible review", "runtime baseline without verify",
    "runtime baseline same as source", "runtime module with verify or backend",
    "runtime sharedlib with verify or direct", "runtime backend without output",
    "runtime verification of JSON operations", "runtime module contracts, generics or recursion",
    "runtime sharedlib contracts, recursion or values above 1024 words",
    "Wasm preconditions", "Wasm non-scalar source", "ABI v1 named records or enums",
    "Linux arm64 or macOS executable outside unary byte arithmetic without preconditions",
    "Windows executable outside unary byte or u64 identity or constant without preconditions",
    "LLVM cross-library outside Boolean or byte identity or constant",
    "generic symbolic proof or export", "workspace import of named enum",
    "exhaustive domain above 65536", "unsupported symbolic domain", "vacuous precondition",
    "unsupported certificate fragment", "examples with multiple files",
    "empty test selection", "unknown edition or CLI version", "--json with --jsonl",
    "conflicting test selectors", "--check with --diff", "conflicting comment policies",
    "--changed-since with --reviewed-comments", "lint --changed-since without policy",
)
STANDALONE = {
    "-h": (), "workspace --help": (), "build --help": (),
    "bootstrap OUTPUT": (), "bootstrap STAGE OUTPUT": (),
    "rebuild OUTPUT": ("--backend c", "--backend direct"),
    "prove SOURCE --modular --recheck SOURCE": (),
    "build --source FILE": ("--trusted-ref REF", "--json", "--target TARGET",
                            "--emit KIND", "--backend BACKEND", "--out DIR"),
    "build SOURCE --json": (),
}


def entries(commands):
    return {f"{name} {option}".rstrip(): "untested"
            for name, options in commands.items() for option in ("", *options)}


def inventory():
    commands = dict(COMMANDS)
    for name, options in PROJECT.items():
        commands[name] = (*options, "--edition 1", "--json", "--jsonl", "--help")
    for name, options in VERSIONED.items():
        commands[f"--cli-version 2 {name} [PATH]"] = (*options, "--edition 1", "--json", "--jsonl")
    return {"production": entries(commands), "targets": dict.fromkeys(TARGETS, "untested"),
            "rejections": dict.fromkeys(REJECTIONS, "untested"), "standalone": entries(STANDALONE)}


SOURCE = """fn identity(x: u8) -> u8
    ensures result == x;
{
    if x == 255 { 0 } else { x }
}

test typical { identity(7) == 7 }
"""
CHECKS = {
    "check boundary.gilt --edition 1 --json": (0, {
        "command": "check", "event": "summary", "exit": 0, "schema_version": 2,
        "status": "passed", "results": [
            {"id": "boundary.gilt", "phase": "types", "status": "passed"}
        ],
        "rerun": ["gilt", "check", "boundary.gilt", "--edition", "1", "--json"],
    }),
    "check boundary.gilt --json": (1, {
        "schema_version": 1, "evidence_kind": "exhaustive-verification",
        "status": "failed", "tests_passed": 0,
        "functions": [{"name": "identity", "status": "failed",
                       "total_inputs": 256, "admitted_inputs": 256}],
        "diagnostics": [{
            "code": "postcondition", "message": "postcondition of `identity` does not hold",
            "start": 37, "end": 48, "counterexample": {"x": 255},
            "branch": {"guard": {"start": 59, "end": 67}, "condition": True,
                       "selected": {"start": 70, "end": 71}, "result": 0},
        }],
    }),
}
CHECKS["test boundary.gilt --json"] = (1, dict(CHECKS["check boundary.gilt --json"][1], tests_passed=1))


def observe(tool, command, expected_exit, expected_json):
    argv = [str(tool), *command.split()]
    with tempfile.TemporaryDirectory() as work:
        (Path(work) / "boundary.gilt").write_text(SOURCE)
        env = {"HOME": work, "TMPDIR": work, "PATH": os.environ["PATH"], "LC_ALL": "C"}
        try:
            result = subprocess.run(argv, cwd=work, env=env, stdin=subprocess.DEVNULL,
                                    capture_output=True, timeout=30)
        except subprocess.TimeoutExpired as error:
            return {"argv": argv, "exit": None, "error": "timeout", "matches": False,
                    "stdout": (error.stdout or b"").decode(errors="backslashreplace"),
                    "stderr": (error.stderr or b"").decode(errors="backslashreplace")}
        except OSError as error:
            return {"argv": argv, "exit": None, "error": str(error), "matches": False,
                    "stdout": "", "stderr": ""}
    stdout = result.stdout.decode()
    stderr = result.stderr.decode()
    try:
        matches = json.dumps(json.loads(stdout), sort_keys=True) == json.dumps(
            expected_json, sort_keys=True)
    except ValueError:
        matches = False
    return {"argv": argv, "exit": result.returncode, "stdout": stdout, "stderr": stderr,
            "matches": matches and result.returncode == expected_exit and not stderr}


def main():
    parser = argparse.ArgumentParser(description=f"Compare against gilt {REVISION}")
    parser.add_argument("production", type=Path)
    parser.add_argument("installed", type=Path)
    parser.add_argument("--sha256", required=True, help="trusted production binary digest")
    parser.add_argument("--out", type=Path, required=True)
    args = parser.parse_args()
    production = args.production.resolve()
    installed = args.installed.resolve()
    with production.open("rb") as binary:
        digest = hashlib.file_digest(binary, "sha256").hexdigest()
    if digest != args.sha256:
        parser.error("production SHA-256 mismatch")
    cases = {}
    scope = inventory()
    for command, expected in CHECKS.items():
        reference = observe(production, command, *expected)
        stage = observe(installed, command, *expected)
        passed = reference["matches"] and stage["matches"]
        cases[command] = {"status": "passing" if passed else "failing",
                          "production": reference, "installed": stage}
        scope["production"][command.replace("boundary.gilt", "FILE")] = cases[command]["status"]
    report = {"production_revision": REVISION, "production_sha256": digest, "inventory": scope,
              "input": SOURCE, "cases": cases}
    with args.out.open("x") as output:
        json.dump(report, output, indent=2)
        output.write("\n")
    return int(any(case["status"] == "failing" for case in cases.values()))


if __name__ == "__main__":
    raise SystemExit(main())
