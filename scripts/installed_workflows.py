import base64
from collections.abc import Callable
from dataclasses import dataclass, field
from enum import Enum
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
import time

import installed_builds
import installed_gates
import installed_proofs


PRODUCTION_SHA256 = "638931288c89ede46b7f767a7728421ce7565f605b08a93ea67085fbf04b2a52"
BOUNDARY = """fn identity(x: u8) -> u8
    ensures result == x;
{
    if x == 255 { 0 } else { x }
}

test typical { identity(7) == 7 }
"""


class Retry(Enum):
    UNCHECKED = "unchecked"


Output = str | dict | list | Callable[[str], bool]


@dataclass(frozen=True)
class Step:
    command: str
    files: dict
    code: int = 0
    stdout: Output = ""
    stderr: str = ""
    env: dict = field(default_factory=dict)
    retry: Retry | list[str] | None = Retry.UNCHECKED
    unchanged: bool = False
    written: dict = field(default_factory=dict)
    reference: tuple[int, Output, str] | None = None
    edits: tuple = ()
    reference_command: str = ""
    reference_env: dict = field(default_factory=dict)


@dataclass(frozen=True)
class Rebuild:
    command: str


def tools(group):
    return ("installed",) if group == "standalone" else ("production", "installed")


def project_output(command, rows, failed=False):
    status = ("passed", "failed", "invalid", "incomplete")[failed]
    summary = {"schema_version": 2, "event": "summary", "command": command.removeprefix("--cli-version 2 ").split()[0],
               "exit": int(failed), "status": status, "rerun": ["gilt", *command.split()]}
    if command.endswith(" --json"):
        return summary | {"results": rows}
    if command.endswith(" --jsonl"):
        return [{"schema_version": 2, "event": "diagnostic" if row["phase"] == "diagnostic" else "result",
                 "result": row} for row in rows] + [summary]
    return "".join((f"error[contract-changed]: protected signatures or contracts changed: \"(result >= x)\"\n"
                    " --> src/main.gilt:2:13\n") if r["phase"] == "diagnostic" else
                   f"{r['status']}  {r['phase']}  {r['id']}\n" +
                   (f"[{r['code']}] " if "code" in r else "") +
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
        yield command+" FILE", Step(command+" boundary.gilt", boundary, 1, failure+help_line+summary)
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


def exhaustive_report(functions, diagnostics):
    return {
        "schema_version": 1, "evidence_kind": "exhaustive-verification",
        "status": "failed" if diagnostics else "passed", "tests_passed": 0, "diagnostics": diagnostics,
        "functions": [{"name": name, "status": status, "admitted_inputs": admitted, "total_inputs": total}
                      for name, status, admitted, total in functions]}


def check(source, functions, diagnostics, reference=None):
    return Step("check input.gilt --json", {"input.gilt": source}, int(bool(diagnostics)),
                exhaustive_report(functions, diagnostics), reference=reference)


def optional_byte_cases():
    signature = "(x:Option<u8>)->Option<u8> ensures "
    identity = ("match x {None=>match result {None=>true,Some(v)=>false},"
                "Some(n)=>match result {None=>false,Some(v)=>n==v}}")
    prefix = "fn opt" + signature
    contract = prefix + identity + "; "
    yield check(contract + "{x}\n", [("opt", "verified", 257, 257)], [])

    def failure(name, start, expression, payload):
        return {"start": start, "end": start+len(expression), "code": "postcondition",
                "message": f"postcondition of `{name}` does not hold",
                "counterexample": {"x": {"case": "None" if payload is None else "Some", "payload": payload}}}

    yield check(contract + "{match x {None=>None,Some(n)=>if n==255 {None} else {x}}}\n",
                [("opt", "failed", 257, 257)], [failure("opt", len(prefix), identity, 255)])
    for first in range(0, 257, 16):
        source = ""
        functions = []
        diagnostics = []
        for index in range(first, min(first+16, 257)):
            name = f"except{index}"
            source += f"fn {name}" + signature
            expression = ("match result {None=>false,Some(v)=>true}" if index == 0 else
                          f"match result {{None=>true,Some(v)=>v!={index-1}}}")
            diagnostics.append(failure(name, len(source), expression, index-1 if index else None))
            functions.append((name, "failed", index+1, 257))
            source += expression + "; {x}\n"
        yield check(source, functions, diagnostics)


def optional_bool_cases():
    line = "fn opt(x:Option<bool>)->Option<bool> {x}\n"
    yield check(line, [("opt", "verified", 3, 3)], [])
    prefix = "fn opt(x:Option<bool>)->Option<bool> ensures "
    identity = ("match x {None=>match result {None=>true,Some(v)=>false},"
                "Some(n)=>match result {None=>false,Some(v)=>n==v}}")
    contract = prefix + identity + "; "
    yield check(contract + "{x}\n", [("opt", "verified", 3, 3)], [])
    for body, admitted, case, payload in (
        ("Some(false)", 1, "None", None),
        ("None", 2, "Some", False),
        ("match x {None=>None,Some(n)=>Some(false)}", 3, "Some", True),
    ):
        yield check(contract + "{" + body + "}\n", [("opt", "failed", admitted, 3)], [
            {"start": len(prefix), "end": len(prefix)+len(identity), "code": "postcondition",
             "message": "postcondition of `opt` does not hold",
             "counterexample": {"x": {"case": case, "payload": payload}}}])


def result_bool_cases():
    line = "fn opt(x:Result<bool,bool>)->Result<bool,bool> {x}\n"
    yield check(line, [("opt", "verified", 4, 4)], [])
    prefix = "fn opt(x:Result<bool,bool>)->Result<bool,bool> ensures "
    identity = ("match x {Ok(n)=>match result {Ok(v)=>n==v,Err(v)=>false},"
                "Err(n)=>match result {Ok(v)=>false,Err(v)=>n==v}}")
    contract = prefix + identity + "; "
    yield check(contract + "{x}\n", [("opt", "verified", 4, 4)], [])
    for body, admitted, case, payload in (
        ("Err(false)", 1, "Ok", False),
        ("Ok(false)", 2, "Ok", True),
        ("match x {Ok(n)=>x,Err(n)=>Ok(n)}", 3, "Err", False),
        ("match x {Ok(n)=>x,Err(n)=>Err(false)}", 4, "Err", True),
    ):
        yield check(contract + "{" + body + "}\n", [("opt", "failed", admitted, 4)], [
            {"start": len(prefix), "end": len(prefix)+len(identity), "code": "postcondition",
             "message": "postcondition of `opt` does not hold",
             "counterexample": {"x": {"case": case, "payload": payload}}}])


def exhaustive_cases():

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
    source += "fn opt(x:Option<u8>)->Option<u8> {x}\n"
    functions.append(("opt", "verified", 257, 257))
    yield "check FILE --json (domains)", ("production", [
        check(source, functions, diagnostics), *optional_byte_cases(), *optional_bool_cases(), *result_bool_cases()])
    line = "fn text(x:string)->string {x}\n"
    start = line.index("{")+1
    unbounded = [("text", "inconclusive", 0, 2**64-1)]
    message = "`text` has an unbounded string input; use `gilt samples` to run concrete examples"
    yield "unsupported exhaustive domain", ("rejections", [check(
        line, unbounded, [dict(start=start, end=start+1, code="verification-limit", message=message)])])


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
        checks = []
        if edition or stream == " --jsonl":
            single = f"check boundary.gilt{edition}{stream}"
            types = [{"phase": "types", "id": "boundary.gilt", "status": "passed"}]
            checks.append(Step(single, {"boundary.gilt": BOUNDARY}, stdout=project_output(single, types)))
        checks.append(Step(command, files, stdout=project_output(command, rows)))
        yield f"check [PATH]{edition}{stream}", checks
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
            steps = [prepare, step] if retry else [step]
            if (edition or stream == " --jsonl") and not (selector or listing or output):
                single = f"test broken.gilt{edition}{stream}"
                failed = {"phase": "test", "status": "failed", "id": "broken.gilt::two"}
                selection = count | {"selected": 1, "detail": "1 selected, 0 filtered out"}
                if stream:
                    reports = [diagnostic | {"id": "broken.gilt"}, failed, selection]
                    expected = project_output(single, reports, 1)
                else:
                    error = "error[test-failed]: test `two` expected true, got false\n --> broken.gilt:1:12\n"
                    excerpt = "1 | test two { false }\n  |            ^^^^^\n"
                    expected = error + excerpt + project_output(single, [failed, selection], 1)
                steps.insert(0, Step(single, {"broken.gilt": "test two { false }\n"}, 1, expected,
                                     retry=[failed["id"]]))
            yield entry, steps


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
                  {"phase": "command", "id": "verify", "status": "error", "code": "missing-dependency",
                   "detail": "verify: " + installed_proofs.MISSING_Z3}]
    yield "build --source FILE --json (missing solver)", ("standalone", [
        Step("build --source src/main.gilt --out app --json", files, 3,
             project_output("verify --json", incomplete, 3), env={"GILT_Z3": "missing-z3"}, unchanged=True)])


BUILD_USAGE = ("gilt: expected build (SOURCE --baseline FILE | --source ID [--trusted-ref REF]) --out DIR "
               "[--target native|web|wasm|all]... [--backend c|direct|llvm] [--emit exe|object|staticlib|sharedlib|module] "
               "[--require-replay FILE [--replay-timeout-ms N]] "
               "[--require-translation-validation [--translation-timeout-ms N]] [--json]\n")


def unsupported(capability, usage=BUILD_USAGE):
    return f"gilt: invalid [unsupported-{capability}]: " + usage.removeprefix("gilt: ")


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
        Step(f"build {installed_builds.SOURCE} --{option} unknown --out app", installed_builds.FILES | prior,
             2, stderr=unsupported(option), unchanged=True)
        for prior in ({}, {"app/program": "previous"}) for option in ("target", "backend")])
    module = "gilt: use --target web or --target wasm with --emit module and no native backend\n"

    def reject(flags, error, installed=BUILD_USAGE):
        return Step(f"{installed_builds.BUILD} {flags} --out app", installed_builds.SHARED, 2, stderr=installed,
                    unchanged=True, reference=(2, "", f"gilt: {error}\n"))

    for target, emit in (("web", "exe"), ("wasm", "exe"), ("native", "module")):
        yield target+" "+emit, ("rejections", [reject(f"--target {target} --emit {emit}",
            f"unsupported target {target} with --emit {emit}", unsupported("emit", module))])
    yield "web or wasm with explicit backend", ("rejections", [
        reject(f"--target {target} --backend direct", f"unsupported target {target} with --backend direct",
               unsupported("backend", module))
        for target in ("web", "wasm")])
    yield "--target both", ("rejections", [reject("--target both",
        "--target both was removed; use --target native --target web", unsupported("target"))])
    yield "file build without baseline", ("rejections", [Step(
        "build identity.gilt --out app", installed_builds.SHARED, 2, stderr=BUILD_USAGE, unchanged=True,
        reference=(2, "", "gilt: expected --baseline FILE\n"))])
    yield "existing output", ("rejections", [
        installed_builds.Build(installed_builds.BUILD+" --out app", installed_builds.SHARED, ("native",), "c"),
        Step(installed_builds.BUILD+" --out app", {"app/sentinel": "old"}, 2, unchanged=True,
             stderr="gilt: cannot publish build to a new directory\n",
             reference=(2, "", "targets: native\ngilt: build output must be a new directory\n"))])
    timeouts = []
    for name, required in (("replay", "--require-replay"), ("translation", "--require-translation-validation")):
        flag = "--"+name+"-timeout-ms"
        step = reject("--target native --backend direct "+flag+" 1", f"{flag} requires {required}")
        yield f"build FILE {flag} N", ("rejections", [step])
        timeouts.append(step)
    yield "timeout without required check", ("rejections", timeouts)


def command_cases(producer):
    def digest(expected):
        return lambda text: hashlib.sha256(text.encode()).hexdigest() == expected

    root = Path(__file__).resolve().parents[1]
    version = "gilt " + (root / "VERSION").read_text().rstrip("\n") + "\n"
    pinned = producer == PRODUCTION_SHA256
    for flag in ("--version", "-V"):
        yield flag, ("production", [Step(flag, {}, stdout=version, env={"PATH": ""}, unchanged=True,
                                         reference=(0, "gilt 0.1.0\n" if pinned else version, ""))])
    guide = (root / "skills/gilt-standalone/SKILL.md").read_bytes().decode()
    reference_guide = (digest("8f065676ac956135c327708a6e6de5d7921b00a42bbe689b72ea67dd06370e3a")
                       if pinned else (root / "skills/gilt/SKILL.md").read_bytes().decode())
    yield "skills", ("production", [Step("skills", {}, stdout=guide, env={"PATH": ""}, unchanged=True,
                                         reference=(0, reference_guide, ""))])

    file_only_usage = digest("35f61636d0aa302180ad31c37b251e4db25a816532df421cdcada8bbba0d9494")

    def usage(text):
        prefix = "gilt --version\ngilt -V\ngilt skills\ngilt init DIR --app counter|checklist|catalog\n"
        prefix += "gilt replay PROJECT [BUTTON ...]\n"
        prefix += "gilt docs [PROJECT] [--store DIR] [--include PROJECT ...] [--open | --check]\n"
        prefix += "gilt docs [PROJECT] [--store DIR] [--json] [--check]\n"
        prefix += "gilt package consumer [PROJECT] --store DIR --workspace MODULES.json --locked VERSION --baseline TRUSTED.gilt [--json]\n"
        prefix += "gilt package api [PROJECT] [--json]\n"
        prefix += "gilt package baseline [PROJECT] --store DIR [--json]\n"
        prefix += "gilt package diff [PROJECT] --store DIR [--json]\n"
        prefix += "gilt package bump [PROJECT] --store DIR [--json]\n"
        prefix += "gilt package publish [PROJECT] --store DIR [--json]\n"
        prefix += "gilt build PROJECT --target native [--target web] --out DIR [--json]\n"
        prefix += "gilt build PROJECT --target web --out DIR [--json]\n"
        prefix += "gilt build PROJECT --target server --out DIR [--json]\n"
        prefix += "gilt --cli-version 2 check [PATH] [--edition 1] [--json | --jsonl]\n"
        prefix += "gilt --cli-version 2 prove [PATH] [--json | --jsonl]\n"
        prefix += "gilt --cli-version 2 exhaustive [PATH] [--json | --jsonl]\n"
        prefix += "gilt exhaustive [PATH] [--json | --jsonl]\n"
        prefix += "gilt --cli-version 2 test [PATH] [--examples FILE] [--filter TEXT | --exact ID] [--json | --jsonl]\n"
        prefix += "gilt --cli-version 2 build [PATH] [--baseline FILE] [--out DIR] [--json | --jsonl]\n"
        prefix += "gilt --cli-version 2 verify [PATH] [--trusted-ref REF] [--json | --jsonl]\n"
        if not text.startswith(prefix):
            return False
        text = text.removeprefix(prefix)
        baseline = "gilt baseline SOURCE [--pin-dependencies] --out FILE\n"
        if text.count(baseline) != 1:
            return False
        text = text.replace(baseline, "gilt baseline SOURCE --out FILE\n")
        library = "[--verify [--baseline FILE] | --library FILE]"
        if text.count(library) != 1:
            return False
        text = text.replace(library, "[--verify [--baseline FILE]]")
        emits = "[--emit exe|object|staticlib|sharedlib|module] [--backend c|direct|llvm]"
        if text.count(emits) != 1:
            return False
        text = text.replace(emits, "[--emit exe|object|module] [--backend c|direct]")
        platforms = (
            "Select one macOS target: --target macos-arm64 or --target macos-x86_64 for direct "
            "executables, macos-arm64 for LLVM shared libraries.\n"
            "Windows: --target windows-x86_64|windows-arm64 --backend direct --emit exe\n"
            "Linux ARM64: --target linux-arm64 --backend direct --emit exe|object|sharedlib\n"
            "Windows DLL: --target windows-x86_64 --backend llvm --emit sharedlib\n"
        )
        if text.count(platforms) != 1:
            return False
        text = text.replace(platforms, "")
        modules = "gilt runtime SOURCE --emit module --out DIR\ngilt runtime SOURCE --emit sharedlib --out DIR\n"
        if text.count(modules) != 1:
            return False
        text = text.replace(modules, "")
        clause = "for a file or single-source project."
        return text.count(clause) == 1 and file_only_usage(text.replace(clause, "for file builds."))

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
native staticlib direct available x86_64-linux-sysv-gilt-v1
native exe direct available x86_64-linux
native module unsupported
web module javascript missing node
web exe unsupported
wasm module c missing clang, missing wasm-ld, missing node
native sharedlib direct missing ld
native exe llvm missing clang, missing ld.bfd
native sharedlib llvm missing clang, missing ld.bfd
native sharedlib c missing missing-cc
macos-arm64 exe direct missing clang, missing ld64.lld
macos-x86_64 exe direct missing clang, missing ld64.lld
macos-arm64 sharedlib llvm missing clang, missing ld64.lld
windows-x86_64 sharedlib llvm missing clang, missing lld-link
wasm exe unsupported
windows-x86_64 exe direct available x86_64-windows
windows-arm64 exe direct available aarch64-windows
linux-arm64 exe direct available aarch64-linux
linux-arm64 object direct available aarch64-linux-aapcs64-gilt-v1
linux-arm64 sharedlib direct available aarch64-linux-aapcs64-gilt-v1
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
        yield label, ("rejections", [Step(command, files, 2, invalid(detail), unchanged=True)])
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
    source = "fn value(x:u8)->u8 { x }\n"
    baseline = json.dumps({"schema_version": 1, "semantics": "proof-pure-unsigned-v2", "functions": {
        "value": {"parameters": [["x", "u8"]], "returns": "u8", "requires": [], "ensures": []}}})
    files = {"modules.json": modules["modules.json"], "b.gilt": source, "trusted.json": baseline}
    digest = hashlib.sha256(source.encode()).hexdigest()
    command = (f"preview b.gilt --function value --baseline trusted.json --expect {digest}"
               " --workspace modules.json --body step(x)")
    summary = {"function": "value", "start": 21, "end": 22, "affected": ["value"],
               "affected_modules": ["b.gilt"], "proof_attempts": 0, "retained_examples": 0,
               "source_sha256": digest, "baseline_sha256": hashlib.sha256(baseline.encode()).hexdigest()}
    candidate = "fn value(x:u8)->u8 { step(x) }\n"
    attempt = {"index": 0, "candidate_sha256": hashlib.sha256(candidate.encode()).hexdigest()}
    message = "expected `u8`, found `bool`"
    invalid = attempt | {"status": "invalid", "workspace": bad | {"errors": {"1": message}},
                         "diagnostics": [{"module": 1, "code": "type", "start": 21, "end": 28, "message": message}]}
    pending = attempt | {"status": "proof-pending", "workspace": good}
    for suffix in ("", " --json"):
        yield "preview FILE --workspace MODULES.json" + suffix, ("standalone", [
            Step(command + suffix, files | {"a.gilt": "fn step(x:u8)->bool { true }"}, 1,
                 summary | {"status": "invalid", "attempts": [invalid]}, unchanged=True),
            Step(command + suffix, files | {"a.gilt": "fn step(x:u8)->u8 { x }"}, 0,
                 summary | {"status": "checked", "attempts": [pending]}, unchanged=True)])


def build_steps(build):
    if "--trusted-ref" in build.command:
        files = build.files | {"contracts.json": build.files["contracts.json"].replace("==", ">=")}
        verify = "verify --trusted-ref HEAD^" + (" --json" if build.command.endswith(" --json") else "")
        rows = [{"phase": "command", "id": "verify", "status": "error", "detail": "trusted input changed: contracts.json"}]
        return [Step(build.command, files, 2, project_output(verify, rows, 2), unchanged=True), build]
    if "--baseline" not in build.command:
        return [build]
    changed = installed_builds.IDENTITY.replace("==", ">=")
    files = build.files | {"identity.gilt": changed}
    baseline = "trusted.json" if "trusted.json" in files else "trusted.gilt"
    message = "contract changed" if baseline == "trusted.json" else "contract or test changed"
    diagnostic = {"source": "identity.gilt", "message": message, "start": 37, "end": 50, "expression": "(result >= x)"}

    def rejected(text):
        try:
            data = json.loads(text)
            proof = data["source_proof"]
            return (data["status"] == proof["status"] == "failed" and data["executables_validated"] is False
                    and all(data[key] == "not-run" for key in ("certificate_replay", "execution", "translation_validation"))
                    and proof["diagnostics"] == [diagnostic] and proof["functions"] == []
                    and proof["source_sha256"] == installed_gates.digest(changed)
                    and proof["baseline_sha256"] == installed_gates.digest(files[baseline]))
        except (ValueError, KeyError, TypeError):
            return False

    stream = build.command.endswith(" --json")
    stderr = "" if stream else f"gilt: identity.gilt: {message} at bytes 37..50: (result >= x)\n"
    return [Step(build.command, files, 1, rejected if stream else "", stderr, unchanged=True), build]


MISSING_CC = "missing C compiler: set CC or install gcc"


def shared_steps(build):
    unavailable = {"CC": "./missing-cc", "PATH": "/missing"}
    if build.command.startswith("runtime "):
        if build.backend == "direct":
            return [build]
        return [Step(build.command, build.files, 2, env=unavailable, unchanged=True,
                     stderr=f"gilt: inc.gilt: incomplete [missing-dependency]: {MISSING_CC}\n",
                     reference=(2, "", "gilt: No such file or directory (os error 2): \n")), build]
    changed, _ = build_steps(build)
    targets = ",".join(build.targets)
    header = f"targets: {targets}\n"

    def rejected(text):
        try:
            data = json.loads(text)
            return (data["status"] == "failed" and data["functions"] == []
                    and data["diagnostics"] == [installed_proofs.changed_contract("identity", 37, 50)]
                    and data["source_sha256"] == installed_gates.digest(changed.files["identity.gilt"])
                    and data["baseline_sha256"] == installed_gates.digest(build.files["trusted.json"]))
        except (ValueError, KeyError, TypeError):
            return False

    refusal = Step(build.command, changed.files, 1, stderr=changed.stderr, unchanged=True,
                   reference=(1, rejected, header))
    solver = {"GILT_Z3": "./missing-z3"}
    direct = build.backend == "direct"
    web = build.targets == ("web",)
    message = installed_proofs.MISSING_Z3 if direct else "missing Node.js executable on PATH" if web else MISSING_CC
    reference = f"{targets}: verification missing ./missing-z3" if direct or web else "native: missing gcc"
    missing = Step(build.command, build.files, 2, stderr=f"gilt: incomplete [missing-dependency]: {message}\n",
                   env=solver if direct else unavailable, reference_env=solver if web else {},
                   reference=(2, "", header+f"gilt: {reference}\n"), unchanged=True)
    return [refusal, missing, build]


def package_cases():
    def project(version, limit, name="shop"):
        manifest = json.loads(installed_builds.PROJECT["gilt.json"])
        manifest["package"] = {"name": name, "version": version,
                               "exports": [{"module": "main", "symbols": ["identity"]}]}
        contracts = json.loads(installed_builds.PROJECT["contracts.json"])
        contracts["src/main.gilt"]["functions"]["identity"]["requires"] = [f"(x <= {limit})"]
        source = "//! Quantities.\n\n/// Keep the input.\n" + installed_builds.IDENTITY.replace(
            "    ensures", f"    requires (x <= {limit});\n    ensures")
        return {f"{name}/gilt.json": json.dumps(manifest), f"{name}/src/main.gilt": source,
                f"{name}/contracts.json": json.dumps(contracts),
                f"{name}/expected.gilt": installed_builds.PROJECT["expected.gilt"]}

    def check(predicate):
        def valid(text):
            try:
                data = json.loads(text)
                return data["schema_version"] == 1 and predicate(data)
            except (ValueError, KeyError, TypeError, IndexError):
                return False
        return valid

    original = project("1.0.0", 50)
    source = original["shop/src/main.gilt"]
    api = {"schema_version": 1, "name": "shop", "version": "1.0.0", "exports": {"main.identity": {
        "id": "main.identity", "module": "main", "name": "identity", "file": "src/main.gilt",
        "start": source.index("fn "), "end": len(source.rstrip()), "parameters": [["x", "u8"]],
        "returns": "u8", "requires": ["(x <= 50)"], "ensures": ["(result == x)"], "dependencies": []}},
        "types": {"u8": {"kind": "integer", "min": "0", "max": "255"}}, "definitions": {}}
    empty = json.dumps({"schema_version": 1, "name": "shop", "releases": []})
    inputs = {path.removeprefix("shop/"): text for path, text in original.items()}
    approval = {"inputs": inputs, "compiler": "gilt " + (Path(__file__).parents[1] / "VERSION").read_text().strip(),
                "api": api, "head": hashlib.sha256(empty.encode()).hexdigest()}
    grant = hashlib.sha256(json.dumps(approval, separators=(",", ":")).encode()).hexdigest()
    initial = original | {"store/shop/history.json": empty, "store/shop.publish": grant}
    published = {"store/shop/docs/shop-1.0.0-source-main.gilt": source}
    store = " --store store"
    setup = Step("package publish shop" + store, initial, stdout="Published shop 1.0.0\n", written=published)
    for suffix in ("", " --json"):
        yield "package api [PROJECT]" + suffix, [Step("package api shop" + suffix, original, unchanged=True,
            stdout=api if suffix else "shop 1.0.0\nmain.identity(x: u8) -> u8\n  requires (x <= 50)\n"
                                      "  ensures (result == x)\nu8: 0..=255\n")]
        for action in ("baseline", "publish", "diff", "bump", "consumer"):
            label = f"package {action} [PROJECT] --store DIR"
            command = f"package {action} shop" + store
            if action == "baseline":
                expected = check(lambda d: d["baseline"] is None and d["candidate"]["api"] == api and
                                 d["candidate"]["inputs"] == inputs and d["candidate"]["proof"]["status"] == "passed"
                                 and d["approval"] == grant) if suffix else "shop 1.0.0: verified candidate, first release\n"
                steps = [Step(command + suffix, initial, stdout=expected, unchanged=True)]
            elif action == "publish":
                expected = check(lambda d: d["status"] == "published" and d["minimum_version"] == "1.0.0"
                                 and d["bump"] == "initial") if suffix else setup.stdout
                steps = [Step(command + suffix, initial, stdout=expected, written=published),
                         Step(command, {}, 2, stderr="release 1.0.0 must be newer than 1.0.0\n", unchanged=True)]
            elif action == "diff":
                def breaking(d):
                    change, = d["changes"]
                    return (d["bump"] == "major" and d["minimum_version"] == "2.0.0"
                            and change["id"] == "main.identity" and change["witness"]["allowed_by"] == "old"
                            and 30 < int(change["witness"]["inputs"]["x"]) <= 50)
                expected = check(breaking) if suffix else lambda text: (
                    "shop: baseline 1.0.0, major 2.0.0" in text and "main.identity" in text and
                    any(f"x={i} allowed by old" in text for i in range(31, 51)))
                steps = [setup, Step(command + suffix, project("2.0.0", 30), stdout=expected, unchanged=True)]
            elif action == "bump":
                steps = [setup]
                for updated in (True, False):
                    expected = check(lambda d, flag=updated: d["updated"] is flag and d["version"] == "1.1.0"
                                     and d["bump"] == "minor") if suffix else (
                        lambda text, verb="set to" if updated else "remains": f"package.version {verb} 1.1.0" in text)
                    steps.append(Step(command + suffix, project("1.0.0", 100) if updated else {}, stdout=expected,
                                      written=project("1.1.0", 100), unchanged=not updated))
            else:
                label += " --workspace MODULES.json --locked VERSION --baseline TRUSTED.gilt"
                command += " --workspace modules.json --locked 1.0.0 --baseline trusted.gilt"
                steps = [setup]
                for limit, status, code in ((30, "passed", 0), (31, "upgrade_failure", 1)):
                    caller = f"fn run(x:u8)->u8 requires x <= {limit}; ensures result == x; {{identity(x)}}\n"
                    files = project("2.0.0", 30) | {"locked.gilt": source, "app.gilt": caller, "trusted.gilt": caller,
                        "modules.json": '[{"file":"locked.gilt"},{"file":"app.gilt","imports":[0]}]'}
                    expected = check(lambda d, result=status: d["status"] == result and d["package"]["bump"] == "major"
                                     and d["calls"][0]["callee"] == "main.identity") if suffix else (
                        lambda text, result=status: f": {result} (inline and modular checks)" in text
                        and "run calls main.identity" in text and "package major" in text)
                    steps.append(Step(command + suffix, files, code, expected, unchanged=True))
            yield label + suffix, steps
    for history in (False, True):
        for option in ("", " --open", " --include PROJECT", " --json", " --check", " --json --check"):
            label = "docs [PROJECT]" + (" --store DIR" if history else "") + option
            command = "docs shop" + (store if history else "") + option.replace("PROJECT", "market")
            files = project("1.1.0", 100) if history else original
            version = "1.1.0" if history else "1.0.0"
            written = {}
            if "--include" in option:
                files = files | project("1.0.0", 50, "market")
                written["shop/.gilt/docs/market-1.0.0-source-main.gilt"] = source
            if "--json" in option:
                expected = check(lambda d, v=version, past=history: d["version"] == v and d["diagnostics"] == []
                                 and d["exports"]["main.identity"]["description"] == "Keep the input."
                                 and d["exports"]["main.identity"]["proof"]["status"] == "verified"
                                 and (not past or d["exports"]["main.identity"]["introduced"] == "1.0.0"))
            elif "--check" in option:
                expected = ""
            else:
                expected = lambda text: text.endswith("/shop/.gilt/docs/index.html\n")
                written[f"shop/.gilt/docs/shop-{version}-source-main.gilt"] = files["shop/src/main.gilt"]
                if "--open" in option:
                    written["opened"] = "index.html\n"
            steps = [setup] if history else []
            steps.append(Step(command, files, stdout=expected, written=written, unchanged=not written))
            yield label, steps


def reviewed(producer=""):
    cases = {entry: ("production", steps) for entry, steps in project_cases()}
    cases.update(exhaustive_cases())
    cases.update(verification_cases())
    cases.update((label, ("standalone", steps)) for label, steps in package_cases())
    cases.update(invalid_builds())
    cases.update(installed_proofs.cases(Step))
    for label, build in installed_builds.shared(producer == PRODUCTION_SHA256):
        group = "production" if label.startswith(("build", "runtime")) else "targets"
        cases[label] = (group, shared_steps(build))
    cases.update(installed_gates.cases(producer))
    for entry in ("bootstrap OUTPUT", "bootstrap STAGE OUTPUT", "rebuild OUTPUT",
                  "rebuild OUTPUT --backend c", "rebuild OUTPUT --backend direct"):
        command = entry.replace("OUTPUT", "first").replace("STAGE", "previous")
        cases[entry] = ("standalone", [Rebuild(command)])
    boolean = installed_gates.boolean(producer)
    contracts = {"src/main.gilt": json.loads(boolean["trusted.json"])}
    proof = json.loads(boolean["proof.json"])
    proof["obligation"]["baseline_sha256"] = installed_gates.digest(
        json.dumps(contracts["src/main.gilt"], sort_keys=True, separators=(",", ":")))
    single = installed_builds.PROJECT | {
        "src/main.gilt": boolean["identity.gilt"], "expected.gilt": "test typical { identity(true) }\n",
        "proof.json": json.dumps(proof), "contracts.json": json.dumps(contracts)}
    contracts["src/second.gilt"] = json.loads(json.dumps(installed_builds.CONTRACT).replace("identity", "other"))
    project = single | {"src/second.gilt": installed_builds.IDENTITY.replace("identity", "other"),
                        "contracts.json": json.dumps(contracts)}
    corrupt = single | {"proof.json": json.dumps(proof | {"steps": ["1", "1", ""]})}
    command = "build --source src/main.gilt --out app --require-replay proof.json"
    cases["multi-file replay"] = ("rejections", [
        installed_gates.Required(command, corrupt, ("native",), "c", "invalid", producer),
        installed_gates.Required(command, single, ("native",), "c", "replay", producer),
        Step("build --source src/main.gilt --out refused --require-replay proof.json", project, 2,
        "selected  scope  project\nerror  command  verify\n"
        "[unsupported-limit] one replay certificate requires a single source\nverify: invalid\n",
        unchanged=True, reference_command="--cli-version 2 build . --out refused --require-replay proof.json",
        reference=(2, "error  command  build\none replay certificate requires a single source\nbuild: invalid\n", ""))])
    cases.update(command_cases(producer))
    cases.update({entry: ("production", [step]) for entry, step in file_cases()})
    cases.update({entry: ("standalone", build_steps(build)) for entry, build in installed_builds.cases()})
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
        ("unknown command", "nonexistent", unsupported("command", "expected a command. Run gilt --help for usage.\n")),
        ("repeated option", "prove identity.gilt --json --json", prove_error),
        ("--recheck without --modular", "prove identity.gilt --recheck trusted.gilt", prove_error),
        ("runtime without output", "runtime identity.gilt",
         "gilt: expected runtime SOURCE [--verify [--baseline FILE] | --library FILE] [--backend c|direct] [--out OUTPUT]\n"),
    ):
        cases["reject " + entry] = ("standalone", [Step(command, inputs, 2, stderr=error, unchanged=True)])
    message = "invalid project arguments; use --edition 1 and see gilt --help for supported options"
    result = {"phase": "command", "id": "check", "status": "error", "code": "unsupported-option", "detail": message}
    versions = []
    files = {"boundary.gilt": BOUNDARY, "previous/program": "previous",
             "gilt.json": json.dumps({"edition": 1, "sources": ["boundary.gilt"],
                                      "verify": {"proof": "required", "contracts": "contracts.json"}})}
    for suffix in ("", " --json", " --jsonl"):
        command = "check . --unknown" + suffix
        cases["reject invalid arguments"][1].append(
            Step(command, installed_builds.PROJECT, 2, project_output(command, [result], 2), unchanged=True))
        for path, (option, value) in product((".", "boundary.gilt"), (("--edition", 1), ("--cli-version", 2))):
            command = f"check {path} {option} 99{suffix}"
            error = {"phase": "command", "id": "check", "status": "error", "detail": f"expected {option} {value}"}
            versions.append(Step(command, files, 2, project_output(command, [error], 2), unchanged=True))
        checks = []
        for path, scope in (("boundary.gilt", "file"), (".", "project")):
            command = f"--cli-version 2 check {path}{suffix}"
            rows = [{"phase": "scope", "id": scope, "status": "selected"},
                    {"phase": "policy", "id": "types", "status": "selected"},
                    *({"phase": phase, "id": "types", "status": "skipped"}
                      for phase in ("examples", "exhaustive", "proof", "baseline")),
                    {"phase": "source", "id": "boundary.gilt", "status": "selected"},
                    {"phase": "types", "id": "boundary.gilt", "status": "passed"}]
            checks.append(Step(command, files, stdout=project_output(command, rows), unchanged=True))
        cases["--cli-version 2 check [PATH]" + suffix] = ("production", checks)
    cases["unknown edition or CLI version"] = ("rejections", versions)
    return cases | {
        "interrupted publication": ("standalone", [
            Step(build + " --target native --target web --out app", inputs, -signal.SIGTERM, unchanged=True),
        ]),
        "missing tool": ("standalone", [
            Step(build + " --out app", inputs, 2, stderr=f"gilt: incomplete [missing-dependency]: {MISSING_CC}\n",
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
                 stderr="gilt: incomplete [unsupported-limit]: exhaustive check incomplete; increase GILT_ARITHMETIC_WORDS\n",
                 env={"GILT_ARITHMETIC_WORDS": "1"}),
        ]),
    }


def command_for(step, role):
    if role == "production" and isinstance(step, installed_gates.Required) and "gilt.json" in step.files:
        return "--cli-version 2 build . --out app --require-replay proof.json --json"
    if role == "production" and isinstance(step, installed_gates.Required) and step.outcome == "fault":
        return "validate-translation identity.gilt faulty"
    if role == "production" and isinstance(step, Step) and step.reference_command:
        return step.reference_command
    return step.command


def matches(rows, steps, tool="installed"):
    if len(rows) != len(steps):
        return False
    for row, step in zip(rows, steps):
        if "error" in row or row.get("argv", [])[1:] != command_for(step, tool).split():
            return False
        if isinstance(step, Rebuild):
            if not rebuilt(row, step):
                return False
            continue
        if isinstance(step, installed_gates.Required):
            if not installed_gates.matches(row, step, tool):
                return False
            continue
        if isinstance(step, installed_builds.Build):
            if not installed_builds.matches(row, step, tool):
                return False
            continue
        code, expected, stderr = step.reference if tool == "production" and step.reference else (
            step.code, step.stdout, step.stderr)
        if (row.get("exit") != code or row.get("stderr") != stderr
                or row.get("written", {}) != step.written
                or (step.unchanged and row.get("unchanged") is not True)
                or (step.code == -signal.SIGTERM and row.get("web_started") is not True)
                or row.get("retry", Retry.UNCHECKED) != step.retry):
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


def comparable_output(step, text):
    if isinstance(step, Step) and (step.edits or step.command.endswith(" --jsonl")):
        return json.dumps([json.loads(line) for line in text.splitlines()], sort_keys=True)
    if isinstance(step, Step) and (isinstance(step.stdout, (dict, list)) or step.command.endswith(" --json")):
        try:
            return json.dumps(json.loads(text), sort_keys=True)
        except ValueError:
            pass
    return text


def differences(observations, steps):
    changes = []
    for index, (reference, installed, step) in enumerate(zip(
            observations["production"], observations["installed"], steps, strict=True)):
        fields = []
        if reference["argv"][1:] != installed["argv"][1:]:
            fields.append("argv")
        if isinstance(step, Step) and step.reference_env and step.reference_env != step.env:
            fields.append("env")
        if reference["exit"] != installed["exit"]:
            fields.append("exit")
        if comparable_output(step, reference["stdout"]) != comparable_output(step, installed["stdout"]):
            fields.append("stdout")
        if reference["stderr"] != installed["stderr"]:
            fields.append("stderr")
        if isinstance(step, installed_builds.Build) and step.pinned_web and not installed_builds.pinned_matches(installed):
            fields.append("pinned_consumer")
        if not fields and not matches([installed], [step], "production"):
            fields.append("production contract")
        if fields:
            changes.append({"step": index, "fields": fields})
    return changes


def snapshot(root):
    return {path: (path.lstat().st_mode, path.read_bytes() if path.is_file() else None)
            for path in root.rglob("*")}


def commit(root, env):
    for args in (["add", "."], ["-c", "user.name=Review", "-c", "user.email=review@example.org",
                                "commit", "--allow-empty", "-qm", "Project inputs"]):
        subprocess.run(["git", *args], cwd=root, env=env, check=True, capture_output=True, timeout=10)


def prepare(root, step, env):
    def write(files):
        for name, text in files.items():
            path = root / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text(text)

    initialize = "--trusted-ref HEAD^" in step.command and not (root / ".git").exists()
    if initialize:
        write(installed_builds.PROJECT)
        subprocess.run(["git", "init", "-q", "--object-format=sha1"], cwd=root, env=env,
                       check=True, capture_output=True, timeout=10)
        commit(root, env)
    write(step.files)
    if initialize:
        commit(root, env)


def workspace(argv, root, env, edits, timeout=10, *, recorded=None):
    with subprocess.Popen(argv, cwd=root, env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                          stderr=subprocess.PIPE) as process:
        lines = bytearray()
        start = 0
        try:
            for text in edits:
                deadline = time.monotonic() + timeout
                while (end := lines.find(b"\n", start)) < 0:
                    remaining = deadline - time.monotonic()
                    if remaining <= 0 or not select.select([process.stdout], [], [], remaining)[0]:
                        raise subprocess.TimeoutExpired(argv, timeout)
                    chunk = os.read(process.stdout.fileno(), 4096)
                    if not chunk:
                        raise ValueError("workspace closed before completing its reply")
                    start = len(lines)
                    lines.extend(chunk)
                start = end + 1
                (root / "a.gilt").write_text(text)
                process.stdin.write(b"[0]\n")
                process.stdin.flush()
                if recorded is not None:
                    recorded.append({"files": {"a.gilt": text}, "stdin": "[0]\n"})
            out, err = process.communicate(timeout=timeout)
        except (subprocess.TimeoutExpired, OSError, ValueError) as error:
            process.kill()
            out, err = process.communicate()
            error.stdout = bytes(lines) + out
            error.stderr = err
            raise
        finally:
            if process.poll() is None:
                process.kill()
        return subprocess.CompletedProcess(argv, process.returncode, bytes(lines)+out, err)


def rebuilt(row, step):
    generations = row.get("generations", [])
    if len(generations) != 2 or not row.get("relocated") or row.get("first_removed") is not True:
        return False
    expected = step.command.split()
    for name, run in zip(("first", "second"), generations):
        if (run.get("argv", [])[1:] != [name if arg == "first" else arg for arg in expected]
                or run.get("exit") != 0 or run.get("stderr") != "" or run.get("stdout") != "passed: 16 solver checks\n"):
            return False
    files = generations[0].get("files", {})
    if (files != generations[1].get("files") or "gilt" in files
            or not {"compiler", "gilt-driver", "driver", "lower", "compiler.in", "scan.in"} <= files.keys()):
        return False
    bootstrap = Path(__file__).resolve().parents[1] / "bootstrap"
    for name in ("compiler.in", "scan.in", "byte_classes.in", "operator_pairs.in", "precedence.in"):
        if files.get(name) != hashlib.sha256((bootstrap/name).read_bytes()).hexdigest():
            return False
    probe = row["relocated"]
    return (probe.get("exit") == 0 and probe.get("stderr") == "" and probe.get("stdout") ==
            "identity: verified (256 admitted inputs / 256 total)\npassed; 0 tests passed\n")


def record_error(row, error):
    row["error"] = str(error)
    if hasattr(error, "cmd"):
        row["failed_argv"] = list(map(str, error.cmd))
    for key in ("stdout", "stderr"):
        stream = getattr(error, key, None)
        if stream is not None:
            if isinstance(stream, bytes):
                stream = stream.decode(errors="backslashreplace")
            row["partial_" + key if key in row else key] = stream


def rebuild(tool, step, root, env):
    row = {"argv": [str(tool), *step.command.split()], "generations": [],
           "input": {"files": {"identity.gilt": installed_builds.IDENTITY}, "env": env}}

    def run(argv):
        result = subprocess.run(argv, cwd=root, env=env, stdin=subprocess.DEVNULL,
                                capture_output=True, timeout=900, text=True)
        return {"argv": argv, "exit": result.returncode, "stdout": result.stdout, "stderr": result.stderr}

    try:
        if "previous" in step.command:
            previous = os.environ.get("GILT_PREVIOUS_COMPILER")
            if not previous:
                raise ValueError("bootstrap STAGE requires GILT_PREVIOUS_COMPILER")
            shutil.copy(previous, root / "previous")
            row["input"]["previous_sha256"] = hashlib.sha256((root / "previous").read_bytes()).hexdigest()
        if step.command.endswith("--backend direct"):
            env["CC"] = str(root / "absent-cc")
        for name in ("first", "second"):
            stage = root / name
            generation = run([str(tool), *step.command.replace("first", name).split()])
            row["generations"].append(generation)
            if generation["exit"]:
                return row
            if os.path.lexists(stage / "gilt"):
                raise ValueError(f"unexpected installed shell: {stage / 'gilt'}")
            generation["files"] = {p.name: hashlib.sha256(p.read_bytes()).hexdigest() for p in stage.iterdir()}
            tool = stage / "gilt-driver"
        shutil.rmtree(root / "first")
        row["first_removed"] = not (root / "first").exists()
        (root / "second").rename(root / "moved")
        (root / "identity.gilt").write_text(installed_builds.IDENTITY)
        row["relocated"] = run([str(root / "moved/gilt-driver"), "check", "identity.gilt"])
    except (OSError, ValueError, subprocess.TimeoutExpired) as error:
        record_error(row, error)
    return row


def observe(tool, steps, role="installed", production=None):
    rows = []
    with tempfile.TemporaryDirectory() as work:
        root = Path(work)
        env = {"HOME": work, "TMPDIR": work, "PATH": os.environ["PATH"], "LC_ALL": "C"}
        for key in ("CC", "GILT_Z3", "LD_LIBRARY_PATH"):
            if key in os.environ:
                env[key] = os.environ[key]
        if "GILT_Z3" not in env and shutil.which("z3"):
            env["GILT_Z3"] = shutil.which("z3")
        for step in steps:
            if isinstance(step, Rebuild):
                return [rebuild(tool, step, root, env)]
            argv = [str(tool), *command_for(step, role).split()]
            build = isinstance(step, installed_builds.Build)
            gate = isinstance(step, installed_gates.Required)
            overrides = step.reference_env if not build and role == "production" and step.reference_env else step.env
            inputs = {"files": dict(step.files), "env": env | overrides, "edits": []}
            row = {"argv": argv, "input": inputs}
            rows.append(row)
            try:
                if "--trusted-ref HEAD^" in step.command and not (root / ".git").exists():
                    inputs["parent"] = installed_builds.PROJECT
                prepare(root, step, env)
                if step.command.startswith("docs ") and "--open" in step.command:
                    opener = root / "xdg-open"
                    opener.write_text('#!/bin/sh\ntest -f "$1" && basename "$1" > opened\n')
                    opener.chmod(0o700)
                    inputs["files"]["xdg-open"] = opener.read_text()
                    inputs["env"]["PATH"] = work + os.pathsep + env["PATH"]
                if build and role == "installed" and step.command.startswith("build ") and (
                        not gate or step.outcome in ("translation", "replay")):
                    row["stage_sha256"] = installed_builds.stage_digest(Path(tool).parent)
                if gate:
                    env["GILT_TRANSLATION_CHECKER"] = str(production)
                    env["GILT_REPLAY_PRODUCER_SHA256"] = step.producer
                    inputs["env"] = env | overrides
                    inputs["outcome"] = step.outcome
                    if step.outcome == "fault":
                        if role == "production":
                            installed_gates.fault_control(tool, root, env)
                            image = root / "faulty"
                            inputs["files_base64"] = {"faulty": base64.b64encode(image.read_bytes()).decode("ascii")}
                            inputs["modes"] = {"faulty": image.stat().st_mode & 0o777}
                        else:
                            argv[0] = installed_gates.faulty_emitter(tool, root, inputs)
                if not build and step.code == -signal.SIGTERM:
                    node = root / "node"
                    node.write_text(f"""#!{sys.executable}
import os, signal, sys
if "identity" in sys.stdin.read():
    open("web-started", "x").close()
    os.kill(os.getppid(), signal.SIGTERM)
""")
                    node.chmod(0o700)
                    inputs["files"]["node"] = node.read_text()
                    env["PATH"] = work + os.pathsep + env["PATH"]
                    inputs["env"] = env | overrides
                if gate or (not build and step.unchanged):
                    before = snapshot(root)
                if not build and step.edits:
                    result = workspace(argv, root, inputs["env"], step.edits, recorded=inputs["edits"])
                else:
                    result = subprocess.run(argv, cwd=root, env=inputs["env"],
                                            stdin=subprocess.DEVNULL, capture_output=True, timeout=60 if build else 30)
                row.update(exit=result.returncode, stdout=result.stdout.decode(errors="backslashreplace"),
                           stderr=result.stderr.decode(errors="backslashreplace"))
                if build:
                    if not result.returncode:
                        boolean = installed_gates.run_boolean if gate and step.outcome == "replay" else None
                        row.update(installed_builds.observe(root, step, env, role, boolean))
                        if "error" in row:
                            break
                    elif gate:
                        row["unchanged"] = before == snapshot(root)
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
                if step.retry is not Retry.UNCHECKED:
                    state = root / ".gilt/failed.json"
                    if state.exists():
                        row["retry"] = json.loads(state.read_bytes())
                        if not isinstance(row["retry"], list):
                            raise ValueError("expected a list of failed test IDs")
                    else:
                        row["retry"] = None
            except (OSError, ValueError, subprocess.SubprocessError) as error:
                record_error(row, error)
                break
    return rows
