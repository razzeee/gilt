import argparse
import hashlib
from itertools import combinations, product
import json
import os
from pathlib import Path
import subprocess
import tempfile

import installed_coverage
import installed_builds
import installed_workflows


REVISION = "3ba8704bca6c9e6160d8b2c20406d68f8b2422aa"
PRODUCTION_SHA256 = "638931288c89ede46b7f767a7728421ce7565f605b08a93ea67085fbf04b2a52"
REQUIRED = tuple(" ".join(filter(None, (replay, validation)))
                 for replay in ("", "--require-replay FILE", "--require-replay FILE --replay-timeout-ms N")
                 for validation in ("", "--require-translation-validation",
                                    "--require-translation-validation --translation-timeout-ms N")
                 if replay or validation)
BUILD = ("--target TARGET", "--out DIR", "--backend BACKEND", "--emit KIND", *REQUIRED)
PROJECT = {
    "init [PATH]": (),
    "explain CODE": (),
    "check [PATH]": (),
    "exhaustive [PATH]": (),
    "test [PATH]": tuple(" ".join(filter(None, (edition, selector, listing, output)))
                         for edition in ("", "--edition 1")
                         for selector in ("", "--filter TEXT", "--exact ID", "--failed")
                         for listing in ("", "--list")
                         for output in ("", "--show-output")
                         if selector or listing or output),
    "bench [PATH]": ("--list", "--filter TEXT", "--exact ID", "--target interpreter",
                     "--target native", "--target wasm", "--samples N", "--save FILE",
                     "--compare FILE"),
    "fmt [PATH]": ("--check", "--diff"),
    "lint [PATH]": ("--deny-warnings", "--deny-comments", "--deny-implementation-comments",
                    "--changed-since REF", "--reviewed-comments REF"),
    "verify [PATH]": ("--changed-since REF", "--reviewed-comments REF",
                      "--trusted-ref REF", "--edition 1 --trusted-ref REF", "--modular"),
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
    "(no arguments)": (),
    "--help": (), "--version": (), "-V": (), "help": ("COMMAND", "--json", "COMMAND --json"),
    "skills": (), "lsp (JSON-RPC)": (), "workspace MANIFEST (JSONL)": (),
    "check FILE": ("--json", "--edition 1 --json"),
    "check --json FILE": (), "check FILE (repaired identity)": (),
    "check FILE --json (arithmetic)": (), "check FILE --json (byte witnesses)": (),
    "check FILE --json (domains)": (), "check FILE --json (project)": (),
    "test FILE": ("--json",), "samples FILE": ("--json",), "bench FILE": ("--json",),
    "test FILE --json (passing example)": (), "test FILE --json (repaired identity)": (),
    "fmt FILE": ("--check",),
    "lint FILE": ("--json", "--deny-comments", "--deny-implementation-comments",
                  "--changed-since REF", "--"),
    "prove FILE": ("--baseline FILE", "--emit DIR", "--modular", "--json", "--modular --json",
                   "--baseline FILE --json", "--modular --baseline FILE", "--modular --baseline FILE --json"),
    "baseline FILE --out FILE": ("--pin-dependencies", "--modular", "--pin-dependencies --modular",
                                 "--json", "--pin-dependencies --json", "--modular --json",
                                 "--pin-dependencies --modular --json"),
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
    "build FILE": ("--baseline FILE", "--view FILE", "--target TARGET ...",
                   *(f"--target TARGET ... {flags}" for flags in REQUIRED), *BUILD),
    "runtime FILE": ("--verify (JSON)", "--baseline FILE", "--backend c", "--backend direct",
                     "--out DIR", "--emit sharedlib", "--emit module"),
}
TARGETS = (
    "native exe c", "native exe llvm", "native exe direct", "native object direct",
    "native staticlib direct", "native sharedlib direct", "native sharedlib c", "linux-x86_64 alias native",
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
    "baseline FILE without --out", "timeout without required check", "unsupported or incomplete required translation",
    "build FILE --translation-timeout-ms N", "build FILE --replay-timeout-ms N",
    *(f"--cli-version 2 {cmd} [PATH] --{check}-timeout-ms N{stream}"
      for cmd, check, stream in product(("build", "verify"), ("translation", "replay"), ("", " --json", " --jsonl"))),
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
    "exhaustive domain above 65536", "unsupported exhaustive domain", "unsupported symbolic domain",
    "vacuous precondition",
    "unsupported certificate fragment", "examples with multiple files",
    "empty test selection", "unknown edition or CLI version", "--json with --jsonl",
    "conflicting test selectors", "--check with --diff", "conflicting comment policies",
    "--changed-since with --reviewed-comments", "lint --changed-since without policy",
)
STANDALONE = {
    "package api [PROJECT]": ("--json",),
    "package baseline [PROJECT] --store DIR": ("--json",),
    "package diff [PROJECT] --store DIR": ("--json",),
    "package bump [PROJECT] --store DIR": ("--json",),
    "package publish [PROJECT] --store DIR": ("--json",),
    "package consumer [PROJECT] --store DIR --workspace MODULES.json --locked VERSION --baseline TRUSTED.gilt": ("--json",),
    "docs [PROJECT]": ("--json", "--check", "--json --check", "--open", "--include PROJECT"),
    "docs [PROJECT] --store DIR": ("--json", "--check", "--json --check", "--open", "--include PROJECT"),
    "preview FILE --workspace MODULES.json": ("--json",),
    "-h": (), "workspace --help": (), "build --help": (),
    "bootstrap OUTPUT": (), "bootstrap STAGE OUTPUT": (),
    "rebuild OUTPUT": ("--backend c", "--backend direct"),
    "prove SOURCE --modular --recheck SOURCE": ("--json", "--baseline SOURCE", "--baseline SOURCE --json",
                                               "--baseline JSON", "--baseline JSON --json"),
    "build --source FILE": ("--trusted-ref REF", "--json", "--target TARGET",
                            "--emit KIND", "--backend BACKEND", "--out DIR"),
    "build SOURCE --json": (),
    "build SOURCE": ("--baseline SOURCE", "--baseline JSON", "--target TARGET ..."),
    "prove SOURCE --baseline SOURCE": ("--json",),
    "prove SOURCE --baseline JSON": ("--json",),
    "prove SOURCE --modular --baseline SOURCE": ("--json",),
    "prove SOURCE --modular --baseline JSON": ("--json",),
    "build --source FILE --target TARGET ...": (),
    "wasm module c": (), "all (native web wasm)": (), "all --emit exe (native)": (),
    "all --emit module (web wasm)": (),
    "reject --recheck without --modular": (),
    "check FILE (arithmetic budget exhausted)": (), "check FILE (i8 and invalid i7)": (),
    "missing tool": (), "interrupted publication": (),
    "reject invalid arguments": (), "reject repeated option": (),
    "reject unknown command": (), "reject runtime without output": (),
    "reject unsupported target or backend": (),
    "reject build without --source": (),
    "reject build SOURCE --source FILE": (),
    "reject build SOURCE --trusted-ref REF": (),
    "reject build --source DIRECTORY": (),
    "reject build --source UNLISTED": (),
    "reject build --source ../src/main.gilt": (),
    "reject build --source FILE --source FILE": (),
    "reject build --source FILE --baseline FILE": (),
    "reject build --source FILE --trusted-ref MISSING": (),
    "build --source FILE --json (missing solver)": (),
}


def entries(commands):
    return {f"{name} {option}".rstrip(): "untested"
            for name, options in commands.items() for option in ("", *options)}


def inventory():
    commands = dict(COMMANDS)
    versioned = {f"--cli-version 2 {cmd} [PATH]": flags for cmd, flags in VERSIONED.items()}
    for name, options in (PROJECT | versioned).items():
        flags = (*options, "--edition 1")
        streams = [f"{flag} {fmt}" for flag in flags for fmt in ("--json", "--jsonl")]
        help_flags = ("--help", "--help --json") if name in PROJECT else ()
        commands[name] = (*flags, "--json", "--jsonl", *help_flags, *streams)
    standalone = entries(STANDALONE)
    sources = ("SOURCE", "SOURCE --baseline SOURCE", "SOURCE --baseline JSON",
               "--source FILE", "--source FILE --trusted-ref REF")
    targets = ("native", "web", "wasm", "all")
    for count in range(len(targets) + 1):
        for selected in combinations(targets, count):
            route = "".join(f" --target {target}" for target in selected)
            for emit in ("", "exe", "module"):
                actual = set(selected or ("native",))
                if "all" in actual:
                    actual.remove("all")
                    actual.update({"": targets[:3], "exe": ("native",), "module": ("web", "wasm")}[emit])
                if (emit == "exe" and actual != {"native"}) or (emit == "module" and "native" in actual):
                    continue
                backends = ("", " --backend c", " --backend direct") if actual == {"native"} else ("",)
                kind = f" --emit {emit}" if emit else ""
                for source, backend, stream in product(sources, backends, ("", " --json")):
                    standalone[f"build {source}{route}{kind}{backend}{stream}"] = "untested"
    return {"production": entries(commands), "targets": dict.fromkeys(TARGETS, "untested"),
            "rejections": dict.fromkeys(REJECTIONS, "untested"), "standalone": standalone}


SOURCE = installed_workflows.BOUNDARY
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


REVIEWED = {
    "check boundary.gilt --edition 1 --json": ("check FILE --edition 1 --json", "07"),
    "check boundary.gilt --json": ("check FILE --json", "09"),
    "test boundary.gilt --json": ("test FILE --json", "10"),
}
SHARED = {
    "check --json FILE", "check FILE (repaired identity)", "check FILE --json (arithmetic)",
    "check FILE --json (byte witnesses)", "check FILE --json (domains)", "check FILE --json (project)",
    "unsupported exhaustive domain",
    "test FILE", "test FILE --json", "unsupported or incomplete required translation",
    "test FILE --json (passing example)", "test FILE --json (repaired identity)",
    "build FILE --translation-timeout-ms N", "build FILE --replay-timeout-ms N",
    "timeout without required check", "stale or invalid replay", "multi-file replay",
    "prove FILE --modular --json", "prove FILE --baseline FILE --json",
    "prove FILE --modular --baseline FILE", "prove FILE --modular --baseline FILE --json",
    "check FILE", "check FILE --json", "exhaustive domain above 65536", "vacuous precondition",
    "--help", "samples FILE", "workspace MANIFEST (JSONL)", "fmt FILE", "fmt FILE --check",
    "baseline FILE without --out", "baseline FILE --out FILE", "prove FILE", "prove FILE --baseline FILE",
    "prove FILE --modular", "prove FILE --json", "build --list-targets",
    "build FILE", "build FILE --baseline FILE", "build FILE --target TARGET ...",
    "build FILE --target TARGET", "build FILE --emit KIND", "build FILE --backend BACKEND",
    "build FILE --out DIR", "runtime FILE", "runtime FILE --backend c",
    "runtime FILE --backend direct", "runtime FILE --out DIR",
    "check [PATH]", "test [PATH]", "verify [PATH]", "check FILE --edition 1 --json",
    "verify [PATH] --trusted-ref REF", "verify [PATH] --edition 1 --trusted-ref REF",
    "native exe c", "native exe direct", "web module javascript", "native module", "web exe",
    "wasm exe", "existing output", "file build without baseline", "changed protected input",
    "conflicting test selectors", "--json with --jsonl", "empty test selection",
    "web or wasm with explicit backend", "--target both",
} | {f"{cmd} [PATH] {flag}" for cmd in ("check", "test", "verify")
     for flag in ("--edition 1", "--json", "--jsonl", "--help")}
SHARED.update(f"test [PATH] {option}" for option in PROJECT["test [PATH]"])
SHARED.update(f"{prefix} {flags}" for prefix in ("build FILE", "build FILE --target TARGET ...")
              for flags in REQUIRED)
SHARED |= {f"{name} {fmt}" for name in SHARED if "[PATH] --" in name
           and not name.endswith(("--help", "--json", "--jsonl")) for fmt in ("--json", "--jsonl")}


def matches(result, command, expected_exit, expected_json):
    if (result.get("argv", [])[1:] != command.split() or result.get("exit") != expected_exit
            or result.get("stderr") != "" or "error" in result):
        return False
    try:
        return json.dumps(json.loads(result.get("stdout", "")), sort_keys=True) == json.dumps(
            expected_json, sort_keys=True)
    except ValueError:
        return False


def audit(cases, workflows=None, producer=""):
    scope = inventory()
    tasks = installed_coverage.follow_up()
    for group in scope.keys() | tasks.keys():
        changed = scope.get(group, {}).keys() ^ tasks.get(group, {}).keys()
        if changed:
            raise ValueError(f"review {group} coverage: {sorted(changed)}")
        if any(status != "untested" for status in scope[group].values()):
            raise ValueError(f"{group} coverage must start untested")
    tests = {}
    if CHECKS.keys() != REVIEWED.keys() or cases.keys() - REVIEWED.keys():
        raise ValueError("review comparison commands")
    retirement = installed_coverage.retirement_cases(tasks)
    if SHARED != retirement:
        raise ValueError(f"review retirement coverage: {sorted(SHARED ^ retirement)}")
    for command, (entry, ticket) in REVIEWED.items():
        if entry != command.replace("boundary.gilt", "FILE") or entry not in scope["production"]:
            raise ValueError(f"review comparison entry: {entry}")
        if command in cases:
            passed = all(matches(cases[command].get(tool, {}), command, *CHECKS[command])
                         for tool in ("production", "installed"))
            scope["production"][entry] = "passing" if passed else "failing"
            tests[entry] = {"case": command, "ticket": ticket}
    reviewed = installed_workflows.reviewed(producer)
    promotion = {group: dict(rows) for group, rows in scope.items() if group != "standalone"}
    if workflows and workflows.keys() - reviewed.keys():
        raise ValueError("review comparison workflows")
    for entry, (group, steps) in reviewed.items():
        if entry not in scope[group] or entry in tests:
            raise ValueError(f"review workflow: {entry}")
        if not workflows or entry not in workflows:
            continue
        observations = workflows[entry]
        passed = all(installed_workflows.matches(observations.get(tool, []), steps, tool)
                     for tool in installed_workflows.tools(group))
        scope[group][entry] = "passing" if passed else "failing"
        tests[entry] = {"commands": [step.command for step in steps], "ticket": "32"}
        if group != "standalone":
            promotion[group][entry] = scope[group][entry]
            reference = [installed_workflows.command_for(step, "production") for step in steps]
            if reference != tests[entry]["commands"]:
                tests[entry]["production_commands"] = reference
            if passed:
                differences = installed_workflows.differences(observations, steps)
                if differences:
                    tests[entry]["differences"] = differences
                    promotion[group][entry] = "incompatible"
    checks = {}
    for group, rows in tasks.items():
        for entry, task in rows.items():
            name = f"{group}: {entry}"
            checks[name] = installed_coverage.current_check(group, entry, task)
            rows[entry] = name
    return {"inventory": scope, "promotion": promotion, "reviewed_tests": tests, "blocking": blockers(scope, promotion),
            "follow_up": tasks, "checks": checks}


def blockers(scope, promotion=None):
    blocking = {"shell_retirement": {}, "default_promotion": {}}
    for group, rows in scope.items():
        gaps = {name: status for name, status in rows.items() if status != "passing"}
        shared = {name: status for name, status in gaps.items()
                  if group == "standalone" or name in SHARED}
        if shared:
            blocking["shell_retirement"][group] = shared
    for group, rows in (scope if promotion is None else promotion).items():
        gaps = {name: status for name, status in rows.items() if status != "passing"}
        if gaps and group != "standalone":
            blocking["default_promotion"][group] = gaps
    return blocking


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
    row = {"argv": argv, "exit": result.returncode, "stdout": result.stdout.decode(),
           "stderr": result.stderr.decode()}
    row["matches"] = matches(row, command, expected_exit, expected_json)
    return row


def exit_status(report, required):
    if required:
        return int(bool(report["blocking"][required]))
    return int(any("failing" in rows.values() for rows in report["inventory"].values()))


def main():
    parser = argparse.ArgumentParser(description=f"Compare against gilt {REVISION} or a local build")
    parser.add_argument("--current-checkout", action="store_true", help="run a local regression only")
    parser.add_argument("production", type=Path)
    parser.add_argument("installed", type=Path)
    parser.add_argument("--sha256", required=True, help="trusted production binary digest")
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--require", choices=("shell_retirement", "default_promotion"))
    parser.add_argument("--workflows", action="store_true", help="run reviewed installed workflows")
    parser.add_argument("--builds", action="store_true", help="also build and execute installed artifacts")
    args = parser.parse_args()
    production = args.production.resolve()
    installed = args.installed.resolve()
    with production.open("rb") as binary:
        digest = hashlib.file_digest(binary, "sha256").hexdigest()
    if digest != args.sha256 or (not args.current_checkout and digest != PRODUCTION_SHA256):
        parser.error("production SHA-256 mismatch")
    shell = installed.with_name("gilt")
    if args.require == "shell_retirement" and os.path.lexists(shell):
        parser.error(f"unexpected installed shell: {shell}")
    cases = {}
    for command, expected in CHECKS.items():
        reference = observe(production, command, *expected)
        stage = observe(installed, command, *expected)
        passed = reference["matches"] and stage["matches"]
        cases[command] = {"status": "passing" if passed else "failing",
                          "production": reference, "installed": stage}
    workflows = {}
    if args.workflows or args.require or args.builds:
        binaries = {"production": production, "installed": installed}
        for entry, (group, steps) in installed_workflows.reviewed(digest).items():
            if group == "standalone" and args.require == "default_promotion":
                continue
            if not args.builds and any(isinstance(step, (installed_builds.Build, installed_workflows.Rebuild))
                                       for step in steps):
                continue
            workflows[entry] = {tool: installed_workflows.observe(binaries[tool], steps, tool, production)
                                for tool in installed_workflows.tools(group)}
    report = {"production_revision": None if args.current_checkout else REVISION, "production_sha256": digest,
              "input": SOURCE, "cases": cases, "workflows": workflows, **audit(cases, workflows, digest)}
    if args.current_checkout:
        report["reference_kind"] = "current_checkout"
    with args.out.open("x") as output:
        json.dump(report, output, indent=2)
        output.write("\n")
    return exit_status(report, args.require)


if __name__ == "__main__":
    raise SystemExit(main())
