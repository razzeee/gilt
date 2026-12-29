from dataclasses import dataclass, field
import hashlib
from itertools import product
import json
import os
from pathlib import Path
import select
import shutil
import signal
import subprocess
import sys
import tempfile

import installed_builds
import installed_proofs


BOUNDARY = """fn identity(x: u8) -> u8
    ensures result == x;
{
    if x == 255 { 0 } else { x }
}

test typical { identity(7) == 7 }
"""


@dataclass(frozen=True)
class Step:
    command: str
    files: dict
    code: int = 0
    stdout: object = ""
    stderr: str = ""
    env: dict = field(default_factory=dict)
    retry: object = False
    unchanged: bool = False
    written: dict = field(default_factory=dict)
    reference: tuple = None
    edits: tuple = ()


def tools(group):
    return ("installed",) if group == "standalone" else ("production", "installed")


def project_output(command, rows, failed=False):
    status = ("passed", "failed", "invalid", "incomplete")[failed]
    summary = {"schema_version": 2, "event": "summary", "command": command.split()[0],
               "exit": int(failed), "status": status, "rerun": ["gilt", *command.split()]}
    if command.endswith(" --json"):
        return summary | {"results": rows}
    if command.endswith(" --jsonl"):
        return [{"schema_version": 2, "event": "diagnostic" if row["phase"] == "diagnostic" else "result",
                 "result": row} for row in rows] + [summary]
    return "".join((f"error[contract-changed]: protected signatures or contracts changed: \"(result >= x)\"\n"
                    " --> src/main.gilt:2:13\n") if r["phase"] == "diagnostic" else
                   f"{r['status']}  {r['phase']}  {r['id']}\n" +
                   (r["detail"] + "\n" if "detail" in r else "") for r in rows) + f"{summary['command']}: {status}\n"


def file_cases():
    boundary = {"boundary.gilt": BOUNDARY}
    repaired = {"repaired.gilt": BOUNDARY.replace("if x == 255 { 0 } else { x }", "x")}
    example = {"example.gilt": "test typical { true }\n"}
    project = {
        "gilt.json": json.dumps({"edition": 1, "sources": ["src", "tests"],
                                 "verify": {"proof": "required", "contracts": "contracts.json"}}),
        "src/main.gilt": installed_builds.IDENTITY,
        "tests/broken.gilt": "fn bad(x:u8)->bool { x }\n",
    }
    checked = {"schema_version": 1, "evidence_kind": "exhaustive-verification", "status": "passed",
               "tests_passed": 0, "diagnostics": [], "functions": [
                   {"name": "identity", "status": "verified", "admitted_inputs": 256, "total_inputs": 256}]}
    types = {"event": "summary", "command": "check", "status": "passed", "schema_version": 2,
             "exit": 0, "rerun": ["gilt", "check", "--json", "src/main.gilt"],
             "results": [{"phase": "types", "id": "src/main.gilt", "status": "passed"}]}
    failure = """identity: failed (256 admitted inputs / 256 total)
error[postcondition]: postcondition of `identity` does not hold
  counterexample: {"x":255}
 --> boundary.gilt:2:13
2 |     ensures result == x;
  |             ^^^^^^^^^^^
  guard 59..67 was true; branch 70..71 returned 0
"""
    help_line = "  help: Trace the returned value for this input and compare it with the `ensures` expression.\n"
    for count, command in enumerate(("check", "test")):
        summary = f"failed; {count} tests passed\n"
        yield command+" FILE", Step(command+" boundary.gilt", boundary, 1, failure+summary,
                                    reference=(1, failure+help_line+summary, ""))
    yield "samples FILE", Step("samples boundary.gilt", boundary, stdout="examples passed: 1\n", reference=(
        0, "passed; 1 tests passed\nExamples only: no universal verification was performed.\n", ""))
    yield "check --json FILE", Step("check --json src/main.gilt", project, stdout=types)
    yield "check FILE --json (project)", Step("check src/main.gilt --json", project, stdout=checked)
    yield "check FILE (repaired identity)", Step(
        "check repaired.gilt", repaired, stdout="identity: verified (256 admitted inputs / 256 total)\npassed; 0 tests passed\n")
    yield "test FILE --json (repaired identity)", Step(
        "test repaired.gilt --json", repaired, stdout=checked | {"tests_passed": 1})
    yield "test FILE --json (passing example)", Step(
        "test example.gilt --json", example, stdout=checked | {"functions": [], "tests_passed": 1})


def exhaustive_cases():
    def check(source, functions, diagnostics):
        expected = {
            "schema_version": 1, "evidence_kind": "exhaustive-verification", "status": "failed",
            "tests_passed": 0, "diagnostics": diagnostics, "functions": [
                {"name": name, "status": status, "admitted_inputs": admitted, "total_inputs": total}
                for name, status, admitted, total in functions]}
        reference = None
        if diagnostics[-1]["code"] == "unsupported-domain":
            other = expected | {"diagnostics": diagnostics[:-1], "functions": [*expected["functions"][:-1],
                                {"name": "opt", "status": "verified", "admitted_inputs": 257, "total_inputs": 257}]}
            if not other["diagnostics"]:
                other["status"] = "passed"
            reference = (int(bool(other["diagnostics"])), other, "")
        return Step("check input.gilt --json", {"input.gilt": source}, 1, expected, reference=reference)

    witnesses = []
    for i in range(256):
        witnesses.append(check(f"fn f(x:u8)->u8 ensures x!={i}; {{x}}\n", [("f", "failed", i+1, 256)], [
            {"start": 23, "end": 26+len(str(i)), "code": "postcondition",
             "message": "postcondition of `f` does not hold", "counterexample": {"x": i}}]))
    yield "check FILE --json (byte witnesses)", ("production", witnesses)
    overflow = "this expression evaluates to {}, but `u8` can only hold values from 0 to 255"
    arithmetic = check("fn inc(x:u8)->u8 {x+1}\nfn dec(y:u8)->u8 {y-1}\nfn div(z:u8)->u8 {1/z}\n",
                       [("inc", "failed", 256, 256), ("dec", "failed", 1, 256), ("div", "failed", 1, 256)],
                       [{"start": pos, "end": pos+3, "code": "arithmetic", "message": message,
                         "counterexample": witness} for pos, message, witness in (
                           (18, overflow.format(256), {"x": 255}), (41, overflow.format(-1), {"y": 0}),
                           (64, "the divisor in `1 / 0` is zero", {"z": 0}))])
    yield "check FILE --json (arithmetic)", ("production", [arithmetic])
    source = "fn pair(x:u8,y:u8)->u8 requires x<=y; {x}\nfn neg(b:bool)->bool {!b}\n"
    functions = [("pair", "verified", 32896, 65536), ("neg", "verified", 2, 2)]
    diagnostics = []
    limit = "exceeds the 65536-input exhaustive verification limit; use `gilt prove` for symbolic verification"
    for label, name, signature, total, code, message in (
        ("vacuous precondition", "empty", "(b:bool)->bool requires false; {b}", 2,
         "vacuous-contract", "admits no inputs; refusing vacuous verification"),
        ("exhaustive domain above 65536", "big", "(x:u8,y:u8,b:bool)->u8 {x}", 131072, "verification-limit", limit),
        (None, "wide", "(x:u64)->u64 {x}", 2**64-1, "verification-limit", limit),
        ("unsupported exhaustive domain", "opt", "(x:Option<u8>)->Option<u8> {x}", 257, "unsupported-domain",
         "has a tagged input; exhaustive check supports bool, u8, i8, u16 and i16 inputs"),
    ):
        line = f"fn {name}{signature}\n"
        start = line.index("{")+1
        diagnostic = {"start": start, "end": start+1, "code": code, "message": f"`{name}` {message}"}
        function = (name, "failed" if name == "empty" else "inconclusive", 0, total)
        if label:
            yield label, ("rejections", [check(line, [function], [diagnostic])])
        diagnostics.append(diagnostic | {"start": len(source)+start, "end": len(source)+start+1})
        functions.append(function)
        source += line
    yield "check FILE --json (domains)", ("production", [check(source, functions, diagnostics)])


def project_cases():
    one, two = "tests/a.gilt::one", "tests/b.gilt::two"
    files = {"gilt.json": json.dumps({"edition": 1, "sources": ["tests"],
                                     "verify": {"proof": "required", "contracts": "contracts.json"}}),
             "tests/a.gilt": "test one { true }\n", "tests/b.gilt": "test two { false }\n"}
    repaired = {"tests/b.gilt": "test two { true }\n"}
    passed = {"phase": "test", "status": "passed", "id": one}
    count = {"phase": "selection", "status": "counted", "id": "test", "selected": 2,
             "filtered": 0, "detail": "2 selected, 0 filtered out"}
    diagnostic = {"phase": "diagnostic", "status": "error", "id": "tests/b.gilt", "line": 1,
                  "column": 12, "diagnostic": {"code": "test-failed", "start": 11, "end": 16,
                  "message": "test `two` expected true, got false", "counterexample": None}}
    failure = [passed, diagnostic, {"phase": "test", "status": "failed", "id": two}, count]
    prepare = Step("test . --json", files, 1, project_output("test . --json", failure, True), retry=[two])
    for edition, stream in product(("", " --edition 1"), ("", " --json", " --jsonl")):
        command = f"check .{edition}{stream}"
        rows = [{"phase": "types", "id": f"tests/{name}.gilt", "status": "passed"} for name in "ab"]
        yield f"check [PATH]{edition}{stream}", [Step(command, files, stdout=project_output(command, rows))]
        for selector, listing, output in product(("", " --filter TEXT", " --exact ID", " --failed"),
                                                 ("", " --list"), ("", " --show-output")):
            entry = f"test [PATH]{edition}{selector}{listing}{output}{stream}"
            command = entry.replace("[PATH]", ".").replace("TEXT", "one").replace(" ID", " " + one)
            retry = selector == " --failed"
            ids = [two] if retry else [one] if selector else [one, two]
            rows = [{"phase": "test", "id": name, "status": "listed" if listing else "passed",
                     **({"detail": "true"} if output and not listing else {})} for name in ids]
            rows.append(count if len(ids) == 2 else count | {
                "selected": 1, "filtered": 1, "detail": "1 selected, 1 filtered out"})
            state = ([two] if retry else None) if listing else []
            step = Step(command, repaired if retry else files | repaired,
                        stdout=project_output(command, rows), retry=state)
            yield entry, [prepare, step] if retry else [step]


def verification_cases():
    files = installed_builds.PROJECT
    main = "src/main.gilt"
    changed = {main: files[main].replace("==", ">="), "expected.gilt": "test typical { identity(7) >= 7 }\n"}
    protected = changed | {"contracts.json": files["contracts.json"].replace("==", ">=")}
    rows = [{"phase": "scope", "id": "project", "status": "selected"},
            *({"phase": phase, "id": main, "status": "passed"} for phase in ("fmt", "types", "lint")),
            {"phase": "test", "id": main, "status": "passed", "count": 0},
            {"phase": "trusted-example", "id": main + "::typical", "status": "passed"},
            {"phase": "function", "id": main + "::identity", "status": "verified"},
            {"phase": "proof", "id": main, "status": "passed"}]
    mismatch = rows[:-2] + [
        {"phase": "diagnostic", "status": "error", "id": main, "line": 2, "column": 13, "diagnostic": {
            "code": "contract-changed", "message": "protected signatures or contracts changed",
            "start": 37, "end": 50, "expression": "(result >= x)", "counterexample": None}},
        {"phase": "proof", "id": main, "status": "failed"}]
    invalid = [{"phase": "command", "id": "verify", "status": "error", "detail": "trusted input changed: contracts.json"}]
    for edition, pin, stream in product(("", " --edition 1"), ("", " --trusted-ref REF"), ("", " --json", " --jsonl")):
        entry = f"verify [PATH]{edition}{pin}{stream}"
        command = entry.replace("[PATH]", ".").replace("REF", "HEAD^")
        code = 2 if pin else 1
        reference = None
        if not pin:
            message = ("protected signature or contract for `identity` changed or disappeared; "
                       "implementation changes cannot authorize specification changes")
            diagnostic = mismatch[-2]["diagnostic"].copy()
            diagnostic.pop("expression")
            diagnostic["message"] = message
            other = project_output(command, [*mismatch[:-2], mismatch[-2] | {"diagnostic": diagnostic}, mismatch[-1]], 1)
            if not stream:
                other = other.replace('protected signatures or contracts changed: "(result >= x)"', message).replace(
                    " --> src/main.gilt:2:13\n", " --> src/main.gilt:2:13\n2 |     ensures (result >= x);\n  |             ^^^^^^^^^^^^^\n")
            reference = (1, other, "")
        reject = Step(command, files | (protected if pin else changed), code,
                      project_output(command, invalid if pin else mismatch, code), unchanged=True, reference=reference)
        accept = Step(command, files, stdout=project_output(command, [installed_builds.TREE, *rows] if pin else rows))
        yield entry, ("production", [reject, accept])
        if pin and not edition and stream == " --json":
            yield "changed protected input", ("rejections", [reject, accept])
    incomplete = [rows[0], {"phase": "source", "id": main, "status": "selected"}, *rows[1:-2],
                  {"phase": "command", "id": "verify", "status": "error", "detail": "verify: missing Z3 executable"}]
    yield "build --source FILE --json (missing solver)", ("standalone", [
        Step("build --source src/main.gilt --out app --json", files, 3,
             project_output("verify --json", incomplete, 3), env={"GILT_Z3": "missing-z3"}, unchanged=True)])


BUILD_USAGE = ("gilt: expected build (SOURCE --baseline FILE | --source ID [--trusted-ref REF]) --out DIR "
               "[--target native|web|wasm|all]... [--backend c|direct] [--emit exe|object|module] "
               "[--require-replay FILE [--replay-timeout-ms N]] "
               "[--require-translation-validation [--translation-timeout-ms N]] [--json]\n")


def invalid_builds():
    files = installed_builds.PROJECT | {"copy.gilt": installed_builds.IDENTITY, "previous/program": "old"}
    selection = "selected  scope  project\nerror  command  verify\nexpected an exact project source ID\nverify: invalid\n"
    for label, args, stdout in (
        ("without --source", "", ""),
        ("SOURCE --source FILE", "src/main.gilt --source src/main.gilt", ""),
        ("SOURCE --trusted-ref REF", "src/main.gilt --baseline copy.gilt --trusted-ref HEAD^", ""),
        ("--source DIRECTORY", "--source src", selection),
        ("--source UNLISTED", "--source copy.gilt", selection),
        ("--source ../src/main.gilt", "--source ../src/main.gilt", selection),
        ("--source FILE --source FILE", "--source src/main.gilt --source src/main.gilt", ""),
        ("--source FILE --baseline FILE", "--source src/main.gilt --baseline contracts.json", ""),
        ("--source FILE --trusted-ref MISSING", "--source src/main.gilt --trusted-ref missing",
         "error  command  verify\ncannot resolve trusted Git reference: missing\nverify: invalid\n"),
    ):
        command = f"build {args}".rstrip() + " --out app"
        yield "reject build " + label, ("standalone", [
            Step(command, files, 2, stdout, "" if stdout else BUILD_USAGE, unchanged=True)])
    yield "reject unsupported target or backend", ("standalone", [
        Step(f"build {installed_builds.SOURCE} --{option} unknown --out app", installed_builds.FILES,
             2, stderr=BUILD_USAGE, unchanged=True) for option in ("target", "backend")])


def command_cases():
    def digest(expected):
        return lambda text: hashlib.sha256(text.encode()).hexdigest() == expected

    usage = digest("35f61636d0aa302180ad31c37b251e4db25a816532df421cdcada8bbba0d9494")
    reference = digest("9190c58c0165d44fc1e1e8ce96764b53ffb320573da9b389513ba3f4175ff6d5")
    yield "--help", ("production", [Step("--help", {}, stdout=usage, reference=(0, reference, ""))])
    for command in ("-h", "workspace --help", "build --help"):
        yield command, ("standalone", [Step(command, {}, stdout=usage)])
    for name, options, description in (
        ("check", "--edition 1 --cli-version 2",
         "Parse and type-check project files. Use --cli-version 2 for types only at either scope."),
        ("test", "--list --filter TEXT --exact ID --failed --show-output",
         "Run named examples without proof. Use --cli-version 2 test [path] [--filter TEXT | --exact ID] "
         "to include configured independent examples. A file without configured examples accepts --examples FILE in version 2."),
        ("verify", "--changed-since REF --reviewed-comments REF --trusted-ref REF --modular",
         "Check format, types, lint, examples and trusted contracts. Use --cli-version 2 verify [path] --trusted-ref REF "
         "[--allow-compatible] for protected review. Exact review accepts --out DIR with --require-replay FILE "
         "or --backend direct --require-translation-validation."),
    ):
        text = (f"gilt {name} [path] {options} [--json | --jsonl]\n{description}\n"
                "Explicit file commands retain legacy behavior unless you select --edition 1 or a new option.\n")
        yield f"{name} [PATH] --help", ("production", [Step(name+" --help", {}, stdout=usage, reference=(0, text, ""))])
    installed = """verification missing missing-z3
translation validation native exe direct linux-x86-64-u8-v1
JSON baseline available
native exe c missing missing-cc
native object direct available x86_64-linux-sysv-gilt-v1
native exe direct available x86_64-linux
native module unsupported
web module javascript missing node
web exe unsupported
wasm module c missing clang, missing wasm-ld, missing node
wasm exe unsupported
"""
    production = """verification missing missing-z3
native exe c missing gcc
native exe llvm missing clang
linux-x86_64 alias native
native exe direct available linux-x86_64
native object direct available linux-x86_64
native staticlib direct available linux-x86_64
native sharedlib direct available linux-x86_64
native module unsupported
linux-arm64 exe direct available
linux-arm64 object direct available
linux-arm64 sharedlib direct available
linux-arm64 module unsupported
macos-arm64 exe direct available
macos-arm64 module unsupported
macos-x86_64 exe direct available
macos-x86_64 module unsupported
windows-x86_64 exe direct available
windows-x86_64 module unsupported
windows-arm64 exe direct available
windows-arm64 module unsupported
windows-x86_64 sharedlib llvm missing clang lld-link
macos-arm64 sharedlib llvm missing clang ld64.lld
web module javascript available
web exe unsupported
wasm module wasm available
wasm exe unsupported
"""
    yield "build --list-targets", ("production", [Step(
        "build --list-targets", {}, stdout=installed, reference=(0, production, ""), unchanged=True,
        env={"PATH": "", "CC": "missing-cc", "GILT_Z3": "missing-z3"})])
    files = {"tests/a.gilt": "test one { true }\n", "gilt.json": json.dumps({
        "edition": 1, "sources": ["tests"], "verify": {"proof": "required", "contracts": "contracts.json"}})}
    for label, command, detail in (
        ("conflicting test selectors", "test . --exact tests/a.gilt::one --failed", "choose one of --filter, --exact, --failed"),
        ("--json with --jsonl", "check . --jsonl --json", "choose one of --json, --jsonl"),
    ):
        def invalid(message):
            return project_output(command, [{"phase": "command", "id": command.split()[0],
                                             "status": "error", "detail": message}], 2)
        yield label, ("rejections", [Step(command, files, 2, invalid("invalid project arguments"),
                                         reference=(2, invalid(detail), ""), unchanged=True)])
    yield "empty test selection", ("rejections", [Step(
        "test . --exact tests/a.gilt::absent", files, 1, "failed  test  no matching workloads\n"
        "counted  selection  test\n0 selected, 1 filtered out\ntest: failed\n", unchanged=True)])
    yield "baseline FILE without --out", ("rejections", [Step(
        "baseline identity.gilt", installed_builds.FILES, 2, stderr="gilt: expected SOURCE --out FILE\n",
        reference=(2, "", "gilt: baseline requires --out <new-file>\n"), unchanged=True)])
    original = "fn f(x:u8)->u8 { x }"
    modules = {"modules.json": json.dumps([{"file": "a.gilt"}, {"file": "b.gilt", "imports": [0]}]),
               "a.gilt": original, "b.gilt": "fn g(x:u8)->u8 { f(x) }"}
    good = {"checked": 2, "errors": {}, "typechecked": True, "proved": False}
    bad = good | {"errors": {"1": "unknown function `f`"}, "typechecked": False}
    yield "workspace MANIFEST (JSONL)", ("production", [Step(
        "workspace modules.json", modules, stdout=[good, bad, good], edits=(original.replace("f(", "other("), original))])


def reviewed():
    cases = {entry: ("production", steps) for entry, steps in project_cases()}
    cases.update(exhaustive_cases())
    cases.update(verification_cases())
    cases.update(invalid_builds())
    cases.update(installed_proofs.cases(Step))
    cases.update(command_cases())
    cases.update({entry: ("production", [step]) for entry, step in file_cases()})
    cases.update({entry: ("standalone", [build]) for entry, build in installed_builds.cases()})
    identity = "fn identity(x:u8)->u8 ensures result==x; {x}\n"
    inputs = {"identity.gilt": identity, "trusted.gilt": identity, "previous/program": "previous"}
    build = "build identity.gilt --baseline trusted.gilt"
    unformatted = {"f.gilt": "fn f(x:u8)->u8{x}"}
    cases["fmt FILE"] = ("production", [
        Step("fmt f.gilt", unformatted, written={"f.gilt": "fn f(x: u8) -> u8\n{\n    x\n}\n"}),
        Step("fmt f.gilt --check", {}, unchanged=True)])
    cases["fmt FILE --check"] = ("production", [
        Step("fmt f.gilt --check", unformatted, 1, stderr="f.gilt needs formatting\n", unchanged=True)])
    prove_error = "gilt: expected prove SOURCE [--baseline FILE] [--modular [--recheck SOURCE]] [--json]\n"
    for entry, command, error in (
        ("invalid arguments", "rebuild", "gilt: expected rebuild OUTPUT [--backend c|direct]\n"),
        ("unknown command", "nonexistent", "gilt: expected a command. Run gilt --help for usage.\n"),
        ("repeated option", "prove identity.gilt --json --json", prove_error),
        ("--recheck without --modular", "prove identity.gilt --recheck trusted.gilt", prove_error),
        ("runtime without output", "runtime identity.gilt",
         "gilt: expected runtime SOURCE [--verify [--baseline FILE]] [--backend c|direct] [--out OUTPUT]\n"),
    ):
        cases["reject " + entry] = ("standalone", [Step(command, inputs, 2, stderr=error, unchanged=True)])
    return cases | {
        "interrupted publication": ("standalone", [
            Step(build + " --target native --target web --out app", inputs, -signal.SIGTERM, unchanged=True),
        ]),
        "missing tool": ("standalone", [
            Step(build + " --out app", inputs, 2, stderr="gilt: missing C compiler: set CC or install gcc\n",
                 env={"CC": "./missing-cc"}, unchanged=True),
        ]),
        "check FILE (i8 and invalid i7)": ("standalone", [
            Step("check signed.gilt", {"signed.gilt": "fn f(x:i8)->i8 ensures result==x; {x}\n"},
                 stdout="f: verified (256 admitted inputs / 256 total)\npassed; 0 tests passed\n"),
            Step("check invalid.gilt", {"invalid.gilt": "fn f(x:i7)->i7 {x}\n"}, 2,
                 stderr="gilt: invalid.gilt: invalid parameter type at bytes 7..9: i7\n"),
        ]),
        "check FILE (arithmetic budget exhausted)": ("standalone", [
            Step("check limit.gilt", {"limit.gilt": "fn f(x:u8)->u8 ensures result+1>x; {x}\n"}, 2,
                 stderr="gilt: exhaustive check incomplete\n", env={"GILT_ARITHMETIC_WORDS": "1"}),
        ]),
    }


def matches(rows, steps, tool="installed"):
    if len(rows) != len(steps):
        return False
    for row, step in zip(rows, steps):
        if "error" in row or row.get("argv", [])[1:] != step.command.split():
            return False
        if isinstance(step, installed_builds.Build):
            if not installed_builds.matches(row, step):
                return False
            continue
        code, expected, stderr = step.reference if tool == "production" and step.reference else (
            step.code, step.stdout, step.stderr)
        if (row.get("exit") != code or row.get("stderr") != stderr
                or row.get("written", {}) != step.written
                or (step.unchanged and row.get("unchanged") is not True)
                or (step.code == -signal.SIGTERM and row.get("web_started") is not True)
                or row.get("retry", False) != step.retry):
            return False
        stdout = row.get("stdout")
        if not isinstance(stdout, str):
            return False
        if callable(expected):
            if not expected(stdout):
                return False
        elif isinstance(expected, str):
            if stdout != expected:
                return False
        else:
            try:
                parsed = ([json.loads(line) for line in stdout.splitlines()]
                          if step.command.endswith(" --jsonl") or step.edits else json.loads(stdout))
            except ValueError:
                return False
            if json.dumps(parsed, sort_keys=True) != json.dumps(expected, sort_keys=True):
                return False
    return True


def snapshot(root):
    return {path: (path.lstat().st_mode, path.read_bytes() if path.is_file() else None)
            for path in root.rglob("*")}


def commit(root, env):
    for args in (["add", "."], ["-c", "user.name=Review", "-c", "user.email=review@example.org",
                                "commit", "--allow-empty", "-qm", "Project inputs"]):
        subprocess.run(["git", *args], cwd=root, env=env, check=True, capture_output=True, timeout=10)


def workspace(argv, root, env, edits):
    with subprocess.Popen(argv, cwd=root, env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                          stderr=subprocess.PIPE) as process:
        lines = []
        try:
            for text in edits:
                if not select.select([process.stdout], [], [], 10)[0]:
                    raise subprocess.TimeoutExpired(argv, 10)
                lines.append(process.stdout.readline())
                (root / "a.gilt").write_text(text)
                process.stdin.write(b"[0]\n")
                process.stdin.flush()
            out, err = process.communicate(timeout=10)
        finally:
            if process.poll() is None:
                process.kill()
        return subprocess.CompletedProcess(argv, process.returncode, b"".join(lines)+out, err)


def observe(tool, steps, role="installed", production=None):
    rows = []
    with tempfile.TemporaryDirectory() as work:
        root = Path(work)
        env = {"HOME": work, "TMPDIR": work, "PATH": os.environ["PATH"], "LC_ALL": "C"}
        for key in ("CC", "GILT_Z3", "LD_LIBRARY_PATH"):
            if key in os.environ:
                env[key] = os.environ[key]
        for step in steps:
            pinned = "--trusted-ref HEAD^" in step.command
            initialize = pinned and not (root / ".git").exists()
            if initialize:
                for name, text in installed_builds.PROJECT.items():
                    path = root / name
                    path.parent.mkdir(parents=True, exist_ok=True)
                    path.write_text(text)
                subprocess.run(["git", "init", "-q", "--object-format=sha1"], cwd=root, env=env,
                               check=True, capture_output=True, timeout=10)
                commit(root, env)
            for name, text in step.files.items():
                path = root / name
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_text(text)
            if initialize:
                commit(root, env)
            argv = [str(tool), *step.command.split()]
            row = {"argv": argv}
            rows.append(row)
            build = isinstance(step, installed_builds.Build)
            try:
                if not build and step.code == -signal.SIGTERM:
                    node = root / "node"
                    node.write_text(f"""#!{sys.executable}
import os, signal, sys
if "identity" in sys.stdin.read():
    open("web-started", "x").close()
    os.kill(os.getppid(), signal.SIGTERM)
""")
                    node.chmod(0o700)
                    env["PATH"] = work + os.pathsep + env["PATH"]
                if not build and step.unchanged:
                    before = snapshot(root)
                if not build and step.edits:
                    result = workspace(argv, root, env, step.edits)
                else:
                    result = subprocess.run(argv, cwd=root, env=env if build else env | step.env,
                                            stdin=subprocess.DEVNULL, capture_output=True, timeout=60 if build else 30)
                row.update(exit=result.returncode, stdout=result.stdout.decode(), stderr=result.stderr.decode())
                if build:
                    if not result.returncode:
                        row.update(installed_builds.observe(root, step, env, role))
                    continue
                if step.code == -signal.SIGTERM:
                    marker = root / "web-started"
                    row["web_started"] = marker.is_file()
                    marker.unlink(missing_ok=True)
                if step.unchanged:
                    row["unchanged"] = before == snapshot(root)
                if step.written:
                    row["written"] = {name: (root / name).read_bytes().decode() if isinstance(expected, str)
                                      else json.loads((root / name).read_bytes())
                                      for name, expected in step.written.items()}
                if step.retry is not False:
                    state = root / ".gilt/failed.json"
                    row["retry"] = json.loads(state.read_bytes()) if state.exists() else None
            except (OSError, ValueError, subprocess.TimeoutExpired) as error:
                row["error"] = str(error)
                break
    return rows
