from dataclasses import dataclass, field
from itertools import product
import json
import os
from pathlib import Path
import signal
import subprocess
import sys
import tempfile

import installed_builds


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


def tools(group):
    return ("installed",) if group == "standalone" else ("production", "installed")


def project_output(command, rows, failed=False):
    status = "failed" if failed else "passed"
    summary = {"schema_version": 2, "event": "summary", "command": command.split()[0],
               "exit": int(failed), "status": status, "rerun": ["gilt", *command.split()]}
    if command.endswith(" --json"):
        return summary | {"results": rows}
    if command.endswith(" --jsonl"):
        return [{"schema_version": 2, "event": "result", "result": row} for row in rows] + [summary]
    return "".join(f"{r['status']}  {r['phase']}  {r['id']}\n" +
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
    yield "check FILE", Step("check boundary.gilt", boundary, 1, failure + "failed; 0 tests passed\n")
    yield "test FILE", Step("test boundary.gilt", boundary, 1, failure + "failed; 1 tests passed\n")
    yield "samples FILE", Step("samples boundary.gilt", boundary, stdout="examples passed: 1\n")
    yield "check --json FILE", Step("check --json src/main.gilt", project, stdout=types)
    yield "check FILE --json (project)", Step("check src/main.gilt --json", project, stdout=checked)
    yield "check FILE (repaired identity)", Step(
        "check repaired.gilt", repaired, stdout="identity: verified (256 admitted inputs / 256 total)\npassed; 0 tests passed\n")
    yield "test FILE --json (repaired identity)", Step(
        "test repaired.gilt --json", repaired, stdout=checked | {"tests_passed": 1})
    yield "test FILE --json (passing example)", Step(
        "test example.gilt --json", example, stdout=checked | {"functions": [], "tests_passed": 1})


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


def reviewed():
    cases = {entry: ("production", steps) for entry, steps in project_cases()}
    cases.update({entry: ("production", [step]) for entry, step in file_cases()})
    cases.update({entry: ("standalone", [build]) for entry, build in installed_builds.cases()})
    identity = "fn identity(x:u8)->u8 ensures result==x; {x}\n"
    inputs = {"identity.gilt": identity, "trusted.gilt": identity, "previous/program": "previous"}
    build = "build identity.gilt --baseline trusted.gilt"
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


def matches(rows, steps):
    if len(rows) != len(steps):
        return False
    for row, step in zip(rows, steps):
        if "error" in row or row.get("argv", [])[1:] != step.command.split():
            return False
        if isinstance(step, installed_builds.Build):
            if not installed_builds.matches(row, step):
                return False
            continue
        if (row.get("exit") != step.code or row.get("stderr") != step.stderr
                or (step.unchanged and row.get("unchanged") is not True)
                or (step.code == -signal.SIGTERM and row.get("web_started") is not True)
                or row.get("retry", False) != step.retry):
            return False
        stdout = row.get("stdout")
        if not isinstance(stdout, str):
            return False
        if isinstance(step.stdout, str):
            if stdout != step.stdout:
                return False
        else:
            try:
                parsed = ([json.loads(line) for line in stdout.splitlines()]
                          if step.command.endswith(" --jsonl") else json.loads(stdout))
            except ValueError:
                return False
            if json.dumps(parsed, sort_keys=True) != json.dumps(step.stdout, sort_keys=True):
                return False
    return True


def snapshot(root):
    return {path: (path.lstat().st_mode, path.read_bytes() if path.is_file() else None)
            for path in root.rglob("*")}


def observe(tool, steps):
    rows = []
    with tempfile.TemporaryDirectory() as work:
        root = Path(work)
        env = {"HOME": work, "TMPDIR": work, "PATH": os.environ["PATH"], "LC_ALL": "C"}
        for key in ("CC", "GILT_Z3", "LD_LIBRARY_PATH"):
            if key in os.environ:
                env[key] = os.environ[key]
        for step in steps:
            for name, text in step.files.items():
                path = root / name
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_text(text)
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
                result = subprocess.run(argv, cwd=root, env=env if build else env | step.env,
                                        stdin=subprocess.DEVNULL, capture_output=True, timeout=60 if build else 30)
                row.update(exit=result.returncode, stdout=result.stdout.decode(), stderr=result.stderr.decode())
                if build:
                    if not result.returncode:
                        row.update(installed_builds.observe(root, step, env))
                    continue
                if step.code == -signal.SIGTERM:
                    marker = root / "web-started"
                    row["web_started"] = marker.is_file()
                    marker.unlink(missing_ok=True)
                if step.unchanged:
                    row["unchanged"] = before == snapshot(root)
                if step.retry is not False:
                    state = root / ".gilt/failed.json"
                    row["retry"] = json.loads(state.read_bytes()) if state.exists() else None
            except (OSError, ValueError, subprocess.TimeoutExpired) as error:
                row["error"] = str(error)
                break
    return rows
