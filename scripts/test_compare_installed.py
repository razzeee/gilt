import base64
import hashlib
import json
from pathlib import Path
import shlex
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

import compare_installed as comparison
import installed_proofs as proofs


class Coverage(unittest.TestCase):
    def test_offline_commands_require_the_selected_version_and_guide(self):
        workflows = comparison.installed_workflows
        root = Path(__file__).resolve().parents[1]
        version = "gilt " + (root / "VERSION").read_text()
        for producer in ("", comparison.PRODUCTION_SHA256):
            cases = workflows.reviewed(producer)
            for command in ("--version", "-V", "skills"):
                group, steps = cases[command]
                self.assertEqual(group, "production")
                step, = steps
                self.assertEqual(step.env["PATH"], "")
                for role in workflows.tools(group):
                    if command == "skills":
                        if producer and role == "production":
                            continue
                        guide = "gilt" if role == "production" else "gilt-standalone"
                        expected = (root / "skills" / guide / "SKILL.md").read_text()
                    else:
                        expected = "gilt 0.1.0\n" if producer and role == "production" else version
                    row = dict(argv=["gilt", command], exit=0, stdout=expected, stderr="", unchanged=True)
                    self.assertTrue(workflows.matches([row], steps, role))
                    for change in (dict(stdout=expected[:-1]), dict(stderr="warning"), dict(exit=1)):
                        self.assertFalse(workflows.matches([row | change], steps, role))

    def test_invalid_versions_cannot_fall_back_to_file_or_project_defaults(self):
        workflows = comparison.installed_workflows
        group, steps = workflows.reviewed()["unknown edition or CLI version"]
        self.assertEqual(group, "rejections")
        self.assertEqual({step.command for step in steps}, {
            f"check {path} {option} 99{stream}" for path in (".", "boundary.gilt")
            for option in ("--edition", "--cli-version") for stream in ("", " --json", " --jsonl")})
        for step in steps:
            argv = ["gilt", *step.command.split()]
            row = dict(argv=argv, exit=2, stderr="", unchanged=True)
            for role in workflows.tools(group):
                detail = "expected --edition 1" if "--edition" in argv else "expected --cli-version 2"
                result = dict(phase="command", id="check", status="error", detail=detail)
                expected = workflows.project_output(step.command, [result], 2)
                if isinstance(expected, list):
                    output = "\n".join(map(json.dumps, expected))
                else:
                    output = json.dumps(expected) if isinstance(expected, dict) else expected
                observed = row | dict(stdout=output)
                self.assertTrue(workflows.matches([observed], [step], role))
                for change in (dict(exit=0), dict(unchanged=False), dict(stdout=output.replace(detail, "failed"))):
                    self.assertFalse(workflows.matches([observed | change], [step], role))

    def test_edition_file_checks_never_run_the_faulty_contract(self):
        workflows = comparison.installed_workflows
        cases = workflows.reviewed()
        for flags in (" --edition 1", " --edition 1 --json", " --edition 1 --jsonl", " --jsonl"):
            command = "check boundary.gilt" + flags
            steps = cases["check [PATH]" + flags][1]
            step, = [step for step in steps if step.command == command]
            self.assertEqual(step.files["boundary.gilt"], comparison.SOURCE)
            self.assertEqual(step.code, 0)
            self.assertEqual(step.stdout, workflows.project_output(command, [
                {"phase": "types", "id": "boundary.gilt", "status": "passed"}]))

    def test_file_example_failure_requires_a_diagnostic_and_retry_id(self):
        workflows = comparison.installed_workflows
        cases = workflows.reviewed()
        for flags in (" --edition 1", " --edition 1 --json", " --edition 1 --jsonl", " --jsonl"):
            steps = cases["test [PATH]" + flags][1]
            step, = [step for step in steps if step.command == "test broken.gilt" + flags]
            self.assertEqual(step.code, 1)
            self.assertEqual(step.retry, ["broken.gilt::two"])
            self.assertIn("test-failed", str(step.stdout))
            self.assertIn("test `two` expected true, got false", str(step.stdout))
            if flags == " --edition 1":
                self.assertIn("1 | test two { false }\n  |            ^^^^^\n", step.stdout)

    def test_versioned_check_refusal_blocks_promotion_at_both_scopes(self):
        workflows = comparison.installed_workflows
        cases = workflows.reviewed()
        for suffix in ("", " --json", " --jsonl"):
            entry = "--cli-version 2 check [PATH]" + suffix
            group, steps = cases[entry]
            self.assertEqual(group, "production")
            self.assertEqual([step.command for step in steps], [
                f"--cli-version 2 check {path}{suffix}" for path in ("boundary.gilt", ".")])
            observations = {"production": [], "installed": []}
            for step in steps:
                row = dict(argv=["gilt", *step.command.split()], exit=2, unchanged=True, stderr="", stdout="")
                message = "expected a command. Run gilt --help for usage."
                if suffix == " --json":
                    row["stdout"] = json.dumps(dict(status="invalid", diagnostics=[
                        dict(code="unsupported-command", message=message)]))
                else:
                    row["stderr"] = f"gilt: invalid [unsupported-command]: {message}\n"
                self.assertFalse(workflows.matches([row], [step]))
                self.assertFalse(workflows.matches([row], [step], "production"))
                self.assertFalse(workflows.matches([row | dict(exit=0)], [step]))
                observations["installed"].append(row)
                scope = "file" if "boundary.gilt" in row["argv"] else "project"
                expected = workflows.project_output(step.command, [
                    dict(status="selected", phase="scope", id=scope),
                    dict(status="selected", phase="policy", id="types"),
                    *(dict(status="skipped", phase=phase, id="types")
                      for phase in ("examples", "exhaustive", "proof", "baseline")),
                    dict(status="selected", phase="source", id="boundary.gilt"),
                    dict(status="passed", phase="types", id="boundary.gilt")])
                if suffix == " --jsonl":
                    expected = "\n".join(map(json.dumps, expected))
                elif suffix == " --json":
                    expected = json.dumps(expected)
                passed = row | dict(exit=0, stdout=expected, stderr="")
                for role in workflows.tools(group):
                    self.assertTrue(workflows.matches([passed], [step], role))
                    self.assertFalse(workflows.matches([passed | dict(stdout=expected.replace("skipped", "passed"))],
                                                       [step], role))
                observations["production"].append(passed)
            report = comparison.audit({}, {entry: observations})
            self.assertEqual(report["blocking"]["default_promotion"]["production"][entry], "failing")

    def test_project_conflicts_require_malformed_arguments_and_reference_detail(self):
        workflows = comparison.installed_workflows
        cases = workflows.reviewed()
        message = "invalid project arguments"
        for entry, reference in (("conflicting test selectors", "choose one of --filter, --exact, --failed"),
                                 ("--json with --jsonl", "choose one of --json, --jsonl")):
            step, = cases[entry][1]
            command = step.command.split()
            row = {"argv": ["gilt", *command], "exit": 2, "stderr": "", "unchanged": True}
            unsupported = message + "; use --edition 1 and see gilt --help for supported options"
            for role, detail in (("installed", message), ("production", reference), (None, unsupported)):
                code = {"code": "unsupported-option"} if role is None else {}
                if command[0] == "test":
                    prefix = "[unsupported-option] " if code else ""
                    output = f"error  command  test\n{prefix}{detail}\ntest: invalid\n"
                else:
                    output = json.dumps({"schema_version": 2, "event": "summary", "command": "check",
                                         "status": "invalid", "exit": 2, "rerun": row["argv"],
                                         "results": [{"phase": "command", "id": "check", "status": "error",
                                                      "detail": detail, **code}]})
                observed = row | {"stdout": output}
                for tool in ("installed", "production"):
                    with self.subTest(entry=entry, detail=detail, tool=tool):
                        self.assertEqual(workflows.matches([observed], [step], tool), role == "production")

    def test_unknown_project_flag_requires_option_code_and_hint(self):
        workflows = comparison.installed_workflows
        steps = workflows.reviewed()["reject invalid arguments"][1]
        command = "check . --unknown"
        step, = (step for step in steps if step.command == command)
        error = "error  command  check\n"
        message = "invalid project arguments"
        hint = "; use --edition 1 and see gilt --help for supported options"
        code = "[unsupported-option] "
        for detail in (code + message + hint, message, message + hint, code + message):
            row = {"argv": ["gilt", *command.split()], "exit": 2, "stderr": "", "unchanged": True,
                   "stdout": f"{error}{detail}\ncheck: invalid\n"}
            self.assertEqual(workflows.matches([row], [step]), detail == code + message + hint)

    def test_unknown_project_flag_requires_structured_code_and_final_summary(self):
        workflows = comparison.installed_workflows
        steps = workflows.reviewed()["reject invalid arguments"][1]
        result = {"phase": "command", "id": "check", "status": "error", "code": "unsupported-option",
                  "detail": "invalid project arguments; use --edition 1 and see gilt --help for supported options"}
        for flag in ("--json", "--jsonl"):
            with self.subTest(flag=flag):
                command = f"check . --unknown {flag}"
                selected = [step for step in steps if step.command == command]
                argv = ["gilt", *command.split()]
                summary = {"schema_version": 2, "event": "summary", "command": "check",
                           "status": "invalid", "exit": 2, "rerun": argv}
                row = {"argv": argv, "exit": 2, "stderr": "", "unchanged": True}
                for missing in (None, "code", "detail"):
                    report = {key: value for key, value in result.items() if key != missing}
                    if flag == "--json":
                        output = json.dumps(summary | {"results": [report]})
                    else:
                        event = json.dumps({"schema_version": 2, "event": "result", "result": report})
                        self.assertFalse(workflows.matches([row | {"stdout": event}], selected))
                        output = event + "\n" + json.dumps(summary)
                    observed = row | {"stdout": output}
                    self.assertEqual(workflows.matches([observed], selected), missing is None)
                    if missing is None:
                        for change in ({"exit": 1}, {"stderr": "error"}, {"unchanged": False}):
                            self.assertFalse(workflows.matches([observed | change], selected))

    def test_installed_rejections_require_the_requested_capability_code(self):
        workflows = comparison.installed_workflows
        cases = workflows.reviewed()
        module = "use --target web or --target wasm with --emit module and no native backend\n"
        usage = workflows.BUILD_USAGE.removeprefix("gilt: ")
        for entry, reasons, message in (
            ("reject unknown command", ["command"], "expected a command. Run gilt --help for usage.\n"),
            ("reject unsupported target or backend", ["target", "backend"] * 2, usage),
            ("--target both", ["target"], usage),
            ("web exe", ["emit"], module),
            ("wasm exe", ["emit"], module),
            ("native module", ["emit"], module),
            ("web or wasm with explicit backend", ["backend", "backend"], module),
        ):
            with self.subTest(entry=entry):
                steps = cases[entry][1]
                rows = [{"argv": ["gilt", *step.command.split()], "exit": 2, "stdout": "", "unchanged": True,
                         "stderr": f"gilt: invalid [unsupported-{reason}]: {message}"}
                        for step, reason in zip(steps, reasons, strict=True)]
                self.assertTrue(workflows.matches(rows, steps))
                if entry == "reject unsupported target or backend":
                    for step in steps[2:]:
                        self.assertEqual(step.files["app/program"], "previous")
                    self.assertFalse(workflows.matches([*rows[:-1], rows[-1] | {"unchanged": False}], steps))
                for error in ("gilt: " + message, "gilt: invalid [unsupported-option]: " + message):
                    self.assertFalse(workflows.matches([rows[0] | {"stderr": error}, *rows[1:]], steps))

    def test_missing_solver_requires_dependency_diagnostic(self):
        workflows = comparison.installed_workflows
        cases = workflows.reviewed()
        message = "missing Z3 executable; set GILT_Z3 or install z3"
        for step in (cases["native exe direct"][1][1], cases["baseline FILE --out FILE"][1][2]):
            row = {"argv": ["gilt", *step.command.split()], "exit": 2, "stdout": "", "unchanged": True,
                   "stderr": f"gilt: incomplete [missing-dependency]: {message}\n"}
            self.assertTrue(workflows.matches([row], [step]))
            self.assertFalse(workflows.matches([row | {"exit": 1}], [step]))
        project, = cases["build --source FILE --json (missing solver)"][1]
        main = "src/main.gilt"
        report = {"schema_version": 2, "event": "summary", "command": "verify", "status": "incomplete",
                  "exit": 3, "rerun": ["gilt", "verify", "--json"], "results": [
                      {"phase": "scope", "id": "project", "status": "selected"},
                      {"phase": "source", "id": main, "status": "selected"},
                      *({"phase": phase, "id": main, "status": "passed"} for phase in ("fmt", "types", "lint")),
                      {"phase": "test", "id": main, "status": "passed", "count": 0},
                      {"phase": "trusted-example", "id": main + "::typical", "status": "passed"},
                      {"phase": "command", "id": "verify", "status": "error",
                       "code": "missing-dependency", "detail": "verify: " + message}]}
        row = {"argv": ["gilt", *project.command.split()], "exit": 3, "stdout": json.dumps(report),
               "stderr": "", "unchanged": True}
        self.assertTrue(workflows.matches([row], [project]))
        report["results"][-1].pop("code")
        self.assertFalse(workflows.matches([row | {"stdout": json.dumps(report)}], [project]))

    def test_incomplete_checks_identify_dependency_or_limit(self):
        workflows = comparison.installed_workflows
        cases = workflows.reviewed()
        cc = "incomplete [missing-dependency]: missing C compiler: set CC or install gcc"
        for entry, index, error in (
            ("runtime FILE --backend c", 0, "inc.gilt: " + cc),
            ("missing tool", 0, cc),
            ("native exe c", 1, cc),
            ("web module javascript", 1, "incomplete [missing-dependency]: missing Node.js executable on PATH"),
            ("check FILE (arithmetic budget exhausted)", 0,
             "incomplete [unsupported-limit]: exhaustive check incomplete; increase GILT_ARITHMETIC_WORDS"),
        ):
            step = cases[entry][1][index]
            row = {"argv": ["gilt", *step.command.split()], "exit": 2, "stdout": "", "unchanged": True,
                   "stderr": f"gilt: {error}\n"}
            self.assertTrue(workflows.matches([row], [step]), entry)

    def test_retirement_does_not_clear_a_different_proof_contract(self):
        workflows = comparison.installed_workflows
        entry = "prove FILE --modular --json"
        weak, passed = workflows.reviewed()[entry][1]
        self.assertEqual(weak.code, 1)
        rows = {"production": [], "installed": []}
        for step in (weak, passed):
            source = step.files["edit.gilt"]
            failed = source == proofs.WEAK
            functions = [{"name": name, "dependencies": ["pick"] if name == "caller" else [],
                          "non_vacuity": "sat", "counterexample_replayed": False,
                          "status": "verified", "counterexample_query": "unsat"} for name in proofs.NAMES]
            diagnostics = []
            if failed:
                functions[0].update(status="inconclusive", counterexample_query="sat")
                diagnostics.append({"code": "contract-insufficient", "start": 40, "end": 47,
                    "message": "`caller` is correct under concrete expansion, but cannot be proved using only its "
                               "callees' published guarantees; strengthen those contracts explicitly"})
            proof = {"schema_version": 1, "semantics": "proof-pure-unsigned-v2", "tests_passed": 0,
                     "proof_mode": "modular", "source_sha256": hashlib.sha256(source.encode()).hexdigest(),
                     "baseline_sha256": None, "status": "failed" if failed else "passed",
                     "functions": functions, "diagnostics": diagnostics}
            row = {"argv": ["gilt", *step.command.split()], "stderr": ""}
            rows["production"].append(row | {"exit": int(failed), "stdout": json.dumps(proof)})
            installed = step.stdout | {"proof_mode": "modular"}
            rows["installed"].append(row | {"exit": step.code, "stdout": json.dumps(installed)})
        report = comparison.audit({}, {entry: rows})
        self.assertEqual(report["inventory"]["production"][entry], "passing")
        self.assertNotIn(entry, report["blocking"]["shell_retirement"]["production"])
        self.assertEqual(report["blocking"]["default_promotion"]["production"][entry], "incompatible")
        self.assertEqual(report["reviewed_tests"][entry]["differences"],
                         [{"step": 0, "fields": ["stdout"]}, {"step": 1, "fields": ["stdout"]}])
        rows["installed"][0]["exit"] = 2
        self.assertFalse(workflows.matches(rows["installed"], [weak, passed]))
        self.assertEqual(comparison.audit({}, {entry: rows})["inventory"]["production"][entry], "failing")
        self.assertEqual(workflows.differences(rows, [weak, passed]),
                         [{"step": 0, "fields": ["exit", "stdout"]}, {"step": 1, "fields": ["stdout"]}])
        rows["installed"][0]["exit"] = 1
        for mode in ({}, {"proof_mode": "inline"}):
            failure = {"status": "failed", "diagnostics": weak.stdout["diagnostics"]} | mode
            rows["installed"][0]["stdout"] = json.dumps(failure)
            self.assertFalse(workflows.matches(rows["installed"], [weak, passed]))

    def test_workspace_preview_requires_dependency_failure_and_repair(self):
        workflows = comparison.installed_workflows
        for suffix in ("", " --json"):
            entry = "preview FILE --workspace MODULES.json" + suffix
            self.assertIn(entry, comparison.audit({})["blocking"]["shell_retirement"]["standalone"])
            group, steps = workflows.reviewed()[entry]
            self.assertEqual(group, "standalone")
            broken, fixed = steps
            self.assertEqual(broken.command, fixed.command)
            self.assertIn("--workspace modules.json", broken.command)
            self.assertEqual(broken.files["trusted.json"], fixed.files["trusted.json"])
            self.assertNotEqual(broken.files["a.gilt"], fixed.files["a.gilt"])
            self.assertEqual(broken.stdout["attempts"][0]["workspace"]["errors"],
                             {"1": "expected `u8`, found `bool`"})
            self.assertEqual(fixed.stdout["attempts"][0]["status"], "proof-pending")
            rows = [{"argv": ["gilt", *s.command.split()], "exit": s.code, "stdout": json.dumps(s.stdout),
                     "stderr": "", "unchanged": True} for s in steps]
            self.assertTrue(workflows.matches(rows, steps))
            self.assertFalse(workflows.matches([rows[1], rows[1]], steps))

    def test_installed_help_limits_replay_to_one_source(self):
        workflows = comparison.installed_workflows
        steps = workflows.reviewed()["--help"][1]
        usage = """gilt --version
gilt -V
gilt skills
gilt init DIR --app counter|checklist|catalog
gilt replay PROJECT [BUTTON ...]
gilt docs [PROJECT] [--store DIR] [--include PROJECT ...] [--open | --check]
gilt docs [PROJECT] [--store DIR] [--json] [--check]
gilt package consumer [PROJECT] --store DIR --workspace MODULES.json --locked VERSION --baseline TRUSTED.gilt [--json]
gilt package api [PROJECT] [--json]
gilt package baseline [PROJECT] --store DIR [--json]
gilt package diff [PROJECT] --store DIR [--json]
gilt package bump [PROJECT] --store DIR [--json]
gilt package publish [PROJECT] --store DIR [--json]
gilt build PROJECT --target native [--target web] --out DIR [--json]
gilt build PROJECT --target web --out DIR [--json]
gilt build PROJECT --target server --out DIR [--json]
gilt --cli-version 2 check [PATH] [--edition 1] [--json | --jsonl]
gilt --cli-version 2 prove [PATH] [--json | --jsonl]
gilt --cli-version 2 exhaustive [PATH] [--json | --jsonl]
gilt exhaustive [PATH] [--json | --jsonl]
gilt --cli-version 2 test [PATH] [--examples FILE] [--filter TEXT | --exact ID] [--json | --jsonl]
gilt --cli-version 2 build [PATH] [--baseline FILE] [--out DIR] [--json | --jsonl]
gilt --cli-version 2 verify [PATH] [--trusted-ref REF] [--json | --jsonl]
gilt bootstrap [STAGE] OUTPUT
gilt rebuild OUTPUT [--backend c|direct]
gilt init [PATH]
gilt samples SOURCE
gilt lsp
gilt workspace MODULES.json
gilt preview FILE --function NAME --baseline FILE --expect SHA256 [--workspace MODULES.json] --body EXPR [--body EXPR ...] [--json]
gilt check [PATH] [--edition 1] [--json | --jsonl]
gilt test [PATH] [--edition 1] [--list] [--filter TEXT | --exact ID | --failed] [--show-output] [--json | --jsonl]
gilt verify [PATH] [--edition 1] [--trusted-ref REF] [--json | --jsonl]
gilt fmt SOURCE [--check]
gilt baseline SOURCE [--pin-dependencies] --out FILE
gilt obligation SOURCE --function NAME --baseline TRUSTED.json --replay PROOF.json [--json]
gilt prove SOURCE [--baseline REVIEWED_SOURCE_OR_JSON] [--modular [--recheck SOURCE]] [--json]
gilt build --list-targets
gilt build SOURCE --baseline FILE --out DIR [OPTIONS]
gilt build --source FILE [--trusted-ref REF] --out DIR [OPTIONS]
gilt runtime SOURCE [--verify [--baseline FILE] | --library FILE] [--backend c|direct] --out OUTPUT
gilt runtime SOURCE --verify [--baseline FILE]
gilt runtime SOURCE --emit module --out DIR
gilt runtime SOURCE --emit sharedlib --out DIR
Build options: [--target native|web|wasm|all]... [--emit exe|object|staticlib|sharedlib|module] [--backend c|direct|llvm] [--json]
Select one macOS target: --target macos-arm64 or --target macos-x86_64 for direct executables, macos-arm64 for LLVM shared libraries.
Windows: --target windows-x86_64|windows-arm64 --backend direct --emit exe
Linux ARM64: --target linux-arm64 --backend direct --emit exe|object|sharedlib
Windows DLL: --target windows-x86_64 --backend llvm --emit sharedlib
Use --require-replay FILE [--replay-timeout-ms N] for a file or single-source project.
Use --require-translation-validation [--translation-timeout-ms N] for native direct executables.
JSONL ends with a summary. For project file checks, use --edition 1 or --jsonl.
"""
        row = {"argv": ["gilt", "--help"], "exit": 0, "stdout": usage, "stderr": ""}
        self.assertTrue(workflows.matches([row], steps))
        self.assertFalse(workflows.matches([row | {"stdout": usage.replace(" [--pin-dependencies]", "")}], steps))
        self.assertFalse(workflows.matches([row | {"stdout": usage.replace("--emit module --out DIR", "--out DIR")}], steps))
        clause = "for a file or single-source project."
        for replacement in ("", "for file builds.", clause + " " + clause, "for a file or multi-source project."):
            with self.subTest(replacement=replacement):
                self.assertFalse(workflows.matches([row | {"stdout": usage.replace(clause, replacement)}], steps))
        self.assertFalse(workflows.matches([row | {"stdout": usage.replace("--jsonl", "--json")}], steps))
        self.assertFalse(workflows.matches([row | {"stdout": usage.replace("|staticlib", "")}], steps))
        self.assertFalse(workflows.matches([row | {"stdout": usage.replace("macos-x86_64", "macos-arm64")}], steps))
        self.assertFalse(workflows.matches([row | {"stdout": usage.replace("windows-x86_64", "windows-arm64")}], steps))

    def test_shared_builds_require_baseline_and_backend_controls(self):
        workflows = comparison.installed_workflows.reviewed()
        for entry in ("native exe c", "native exe direct", "web module javascript", "build FILE --target TARGET ..."):
            with self.subTest(entry=entry):
                _, steps = workflows[entry]
                reject, missing, build = steps
                self.assertEqual(reject.command, build.command)
                self.assertEqual(missing.command, build.command)
                self.assertEqual(reject.files["trusted.json"], build.files["trusted.json"])
                self.assertNotEqual(reject.files["identity.gilt"], build.files["identity.gilt"])
                self.assertTrue(reject.unchanged and missing.unchanged)
                self.assertTrue(missing.env)
                self.assertFalse(reject.reference[1]('{"status":"failed"}'))
        self.assertIn("missing C compiler", workflows["runtime FILE --backend c"][1][0].stderr)
        self.assertIn("CC", workflows["runtime FILE --backend direct"][1][-1].env)

    def test_project_replay_requires_success_and_source_count_refusal(self):
        workflows = comparison.installed_workflows
        steps = workflows.reviewed()["multi-file replay"][1]
        reject = steps[-1]
        row = {"argv": ["gilt", *reject.command.split()], "exit": 2, "stdout": "",
               "stderr": workflows.BUILD_USAGE, "unchanged": True}
        self.assertFalse(workflows.matches([row], [reject]))
        detail = "one replay certificate requires a single source"
        for prefix in ("[unsupported-limit] ", "", "[unsupported-option] "):
            output = f"selected  scope  project\nerror  command  verify\n{prefix}{detail}\nverify: invalid\n"
            observed = row | {"stdout": output, "stderr": ""}
            self.assertEqual(workflows.matches([observed], [reject]), prefix == "[unsupported-limit] ")
        reference = row | {"argv": "gilt --cli-version 2 build . --out refused --require-replay proof.json".split(),
                           "stdout": f"error  command  build\n{detail}\nbuild: invalid\n", "stderr": ""}
        self.assertTrue(workflows.matches([reference], [reject], "production"))
        self.assertEqual([s.outcome for s in steps[:-1]], ["invalid", "replay"])
        self.assertNotEqual(steps[0].files["proof.json"], steps[1].files["proof.json"])
        self.assertNotIn("src/second.gilt", steps[0].files)

    def test_proof_rejects_missing_spans_and_malformed_names(self):
        step = proofs.proof(comparison.installed_workflows.Step, proofs.WEAK, False, "trusted.json",
                            " --json", shared=True)
        report = {"schema_version": 1, "semantics": "proof-pure-unsigned-v2", "tests_passed": 0,
                  "proof_mode": "inline", "source_sha256": hashlib.sha256(proofs.WEAK.encode()).hexdigest(),
                  "baseline_sha256": hashlib.sha256(proofs.FILES["trusted.json"].encode()).hexdigest(),
                  "status": "failed", "functions": [], "diagnostics": [{"code": "contract-changed"}]}
        self.assertFalse(step.reference[1](json.dumps(report)))
        report.update(source_sha256=hashlib.sha256(proofs.BROKEN.encode()).hexdigest(),
                      functions=[{"name": []}, {"name": "pick"}, {"name": "caller"}])
        broken = proofs.proof(comparison.installed_workflows.Step, proofs.BROKEN, False, "trusted.json", " --json")
        self.assertFalse(broken.stdout(json.dumps(report)))

    def test_pinned_build_rejects_protected_changes_on_the_same_route(self):
        entry = "build --source FILE --trusted-ref REF --target web --target wasm --emit module --json"
        reject, build = comparison.installed_workflows.reviewed()[entry][1]
        self.assertEqual(reject.command, build.command)
        self.assertNotEqual(reject.files["contracts.json"], build.files["contracts.json"])
        self.assertEqual(reject.code, 2)
        self.assertIn("trusted input changed: contracts.json", str(reject.stdout))
        self.assertTrue(reject.unchanged)

    def test_translation_rejects_an_emitter_fault_before_publication(self):
        steps = comparison.installed_workflows.reviewed()["build FILE --require-translation-validation"][1]
        fault = next(step for step in steps if step.outcome == "fault")
        self.assertIn("213", fault.files["identity.gilt"])
        row = {"argv": ["gilt", *fault.command.split()], "exit": 2, "stdout": "", "unchanged": True,
               "stderr": "gilt: translation validation failed\n{}\n"}
        self.assertFalse(comparison.installed_workflows.matches([row], [fault]))

    def test_translation_fault_runs_the_selected_package_launcher(self):
        workflows = comparison.installed_workflows
        fault, _ = workflows.reviewed()["build FILE --require-translation-validation"][1]
        with tempfile.TemporaryDirectory() as work:
            tool = Path(work) / "gilt"
            tool.write_text("#!/bin/sh\necho packaged\nexit 2\n")
            tool.chmod(0o700)
            row, = workflows.observe(tool, [fault])
            self.assertEqual(row.get("stdout"), "packaged\n", row.get("error"))

    def test_translation_fault_inputs_replay_after_workspace_removal(self):
        workflows = comparison.installed_workflows
        steps = workflows.reviewed()["build FILE --require-translation-validation"][1]
        fault = next(step for step in steps if step.outcome == "fault")
        with tempfile.TemporaryDirectory() as work:
            stage = Path(work)
            tool = stage / "gilt-driver"
            tool.write_text("""#!/bin/sh
if [ "$1" = build ]; then
    mkdir original
    "$(dirname "$0")/elf" > original/program
fi
""")
            tool.chmod(0o700)
            emitter = stage / "elf"
            emitter.write_text("#!/bin/sh\nprintf 'image\\270\\325\\000\\000\\000'\n")
            emitter.chmod(0o700)
            for name in ("driver compiler scan pure lower scalar.h scalar.mjs scalar.smt2 baseline "
                         "native_io.c runtime.c project samples response report projects").split():
                (stage / name).touch()
            for role in ("production", "installed"):
                with self.subTest(role=role):
                    row, = workflows.observe(tool, [fault], role, production=tool)
                    inputs = json.loads(json.dumps(row["input"]))
                    self.assertFalse(Path(inputs["env"]["HOME"]).exists())
                    expected = bytes.fromhex("696d616765 b8 d4 00 00 00")
                    if role == "production":
                        self.assertEqual(base64.b64decode(inputs["files_base64"]["faulty"]), expected)
                    else:
                        self.assertEqual(row["argv"][0], "./faulty/gilt-driver")
                        replay = stage / "replay/faulty"
                        replay.mkdir(parents=True)
                        for target, source in inputs["stage_copies"].items():
                            path = replay.parent / target
                            path.write_bytes((stage / source).read_bytes())
                            path.chmod(0o700)
                        replacement = replay / "elf"
                        replacement.write_text(inputs["files"]["faulty/elf"])
                        replacement.chmod(inputs["modes"]["faulty/elf"])
                        emitter.unlink()
                        self.assertEqual(subprocess.check_output([replacement], timeout=10), expected)

    def test_retirement_requires_observations_for_every_command(self):
        workflows = comparison.installed_workflows.reviewed()
        reviewed = {value[0] for value in comparison.REVIEWED.values()}
        for group, gaps in comparison.audit({})["blocking"]["shell_retirement"].items():
            for entry in gaps.keys() - reviewed:
                self.assertIn(entry, workflows.keys())
                self.assertEqual(workflows[entry][0], group)
                self.assertFalse(comparison.installed_workflows.matches([], workflows[entry][1]))
        steps = workflows["rebuild OUTPUT --backend direct"][1]
        row = {"argv": ["gilt", "rebuild", "first", "--backend", "direct"], "exit": 0,
               "stdout": "passed: 16 solver checks\n", "stderr": ""}
        self.assertFalse(comparison.installed_workflows.matches([row], steps))

    def test_required_builds_keep_both_budgets_and_reject_wrong_failures(self):
        validation = "gilt: invalid [unsupported-proof]: translation validation requires one native direct executable\n"
        entry = ("build FILE --target TARGET ... --require-replay FILE --replay-timeout-ms N "
                 "--require-translation-validation --translation-timeout-ms N")
        steps = comparison.installed_workflows.reviewed()[entry][1]
        self.assertIn("--target native --target web", steps[0].command)
        self.assertIn("--replay-timeout-ms 9000", steps[0].command)
        self.assertIn("--translation-timeout-ms 8000", steps[0].command)
        self.assertTrue(any("--translation-timeout-ms 0" in step.command for step in steps))
        for outcome in ("invalid", "expired"):
            control = next(step for step in steps if step.outcome == outcome)
            self.assertIn("--require-translation-validation", control.command)
            self.assertTrue(any(step.outcome == outcome and step.targets == ("native", "web") for step in steps))
            self.assertIn("--replay-timeout-ms " + ("0 " if outcome == "expired" else "9000 "), control.command)
            self.assertFalse(comparison.installed_workflows.matches([{
                "argv": ["gilt", *control.command.split()], "exit": 2, "stdout": "", "unchanged": True,
                "stderr": validation}], [control]))
        row = {"argv": ["gilt", *steps[0].command.split()], "exit": 2, "stdout": "",
               "stderr": validation, "unchanged": True}
        self.assertTrue(comparison.installed_workflows.matches([row], steps[:1]))
        for change in ({"unchanged": False}, {"stderr": "gilt: expected a command\n"},
                       {"argv": row["argv"][:-2]}):
            self.assertFalse(comparison.installed_workflows.matches([row | change], steps[:1]))
        for outcome, status, error in (
            ("expired", 1, "gilt obligation: incomplete [proof-incomplete]: certificate replay timed out\n"),
            ("deadline", 2, "gilt: incomplete [proof-incomplete]: translation validation timed out\n"),
            ("integer", 1, "gilt obligation: invalid [unsupported-proof]: unsupported function: "
                           "expected call-free Boolean expressions within replay limits\n"),
        ):
            step = next(step for step in steps if step.outcome == outcome)
            observed = row | {"argv": ["gilt", *step.command.split()], "exit": status, "stderr": error}
            self.assertTrue(comparison.installed_workflows.matches([observed], [step]))
            wrong = observed | {"stderr": error.replace("proof-incomplete", "proof-inconclusive")
                                               .replace("unsupported-proof", "unsupported-option")}
            self.assertFalse(comparison.installed_workflows.matches([wrong], [step]))

    def test_boolean_translation_requires_the_refusal_and_checker_evidence(self):
        workflows = comparison.installed_workflows
        entry = "build FILE --require-replay FILE --require-translation-validation"
        step, = (s for s in workflows.reviewed()[entry][1] if s.outcome == "unsupported")
        header = ("gilt: invalid [unsupported-proof]: translation validation requires "
                  "one u8 input and a matching result\n")
        evidence = {"translation_validation": "unsupported", "inputs_checked": 0,
                    "source_sha256": hashlib.sha256(step.files["identity.gilt"].encode()).hexdigest()}
        checker = json.dumps(evidence) + "\n"
        row = {"argv": ["gilt", *step.command.split()], "exit": 2, "stdout": "",
               "stderr": header + checker, "unchanged": True}
        for change in ({"exit": 1}, {"stdout": checker},
                       {"stderr": "gilt: translation validation failed\n" + checker},
                       {"stderr": header.replace("unsupported-proof", "unsupported-option") + checker},
                       {"stderr": header + checker + "extra diagnostic\n"},
                       {"stderr": header + json.dumps(evidence | {"inputs_checked": 1})},
                       {"stderr": header + json.dumps(evidence | {"source_sha256": "0" * 64})},
                       {"stderr": header + json.dumps(evidence | {"translation_validation": "failed"})}):
            with self.subTest(change=change):
                self.assertFalse(workflows.matches([row | change], [step]))
        self.assertTrue(workflows.matches([row], [step]))

    def test_build_rejections_check_the_specific_compiler_error_and_publication(self):
        steps = comparison.installed_workflows.reviewed()["web exe"][1]
        step, = steps
        row = {"argv": ["gilt", *step.command.split()], "exit": 2, "stdout": "", "unchanged": True,
               "stderr": "gilt: unsupported target web with --emit exe\n"}
        self.assertTrue(comparison.installed_workflows.matches([row], steps, "production"))
        for change in ({"unchanged": False}, {"stderr": "gilt: expected --baseline FILE\n"}):
            self.assertFalse(comparison.installed_workflows.matches([row | change], steps, "production"))
        self.assertFalse(comparison.installed_workflows.matches([row], steps, "installed"))

    def test_byte_abi_rejects_the_other_integer_representation(self):
        import shutil
        if not shutil.which("node"):
            self.skipTest("requires Node")
        with tempfile.TemporaryDirectory() as work:
            root = Path(work)
            for role, kind in (("production", "bigint"), ("installed", "number")):
                module = root / "program.mjs"
                module.write_text(f"export function identity(x) {{if(typeof x !== '{kind}') throw Error();return x}}")
                self.assertEqual(comparison.installed_builds.execute(root, "web", None, pinned=role == "production"),
                                 "".join(f"{i}\n" for i in range(256)))
                cast = "Number" if kind == "bigint" else "BigInt"
                module.write_text(f"export function identity(x) {{return {cast}(x)}}")
                with self.assertRaises(ValueError):
                    comparison.installed_builds.execute(root, "web", None, pinned=role == "production")

    def test_failed_byte_consumer_keeps_earlier_results_and_replay_command(self):
        import shutil
        if not shutil.which("node"):
            self.skipTest("requires Node")
        workflows = comparison.installed_workflows
        case = workflows.reviewed(workflows.PRODUCTION_SHA256)["build FILE --target TARGET ..."][1][-1]
        with tempfile.TemporaryDirectory() as work:
            root = Path(work)
            out = root / "app"
            out.mkdir()
            (out / "build.json").write_text("{}")
            for name, value in case.files.items():
                (root / name).write_text(value)
            program = out / "program"
            program.write_text("#!/bin/sh\necho native\n")
            program.chmod(0o700)
            (out / "program.mjs").write_text(
                "export function identity(x){if(x===2){console.error('stopped');process.exit(7)}return x}")
            row = comparison.installed_builds.observe(root, case, None)
            self.assertEqual(row["results"], {"native": "native\n"})
            self.assertEqual(row["pinned_consumer"]["exit"], 0)
            failure = row["failed_consumer"]
            self.assertEqual(failure["target"], "web")
            self.assertEqual(failure["exit"], 7)
            self.assertEqual(failure["stdout"], "0\n1\n")
            self.assertEqual(failure["stderr"], "stopped\n")
            replay = subprocess.run(failure["argv"], cwd=root / failure["cwd"], input=failure["stdin"],
                                    text=True, capture_output=True, timeout=10)
            self.assertEqual((replay.returncode, replay.stdout, replay.stderr), (7, "0\n1\n", "stopped\n"))

    def test_promotion_uses_the_same_bigint_caller_for_both_modules(self):
        import shutil
        if not shutil.which("node"):
            self.skipTest("requires Node")
        workflows = comparison.installed_workflows
        for entry in ("web module javascript", "build FILE --target TARGET", "build FILE --target TARGET ..."):
            case = workflows.reviewed(workflows.PRODUCTION_SHA256)[entry][1][-1]
            with tempfile.TemporaryDirectory() as work:
                root = Path(work)
                out = root / "app"
                out.mkdir()
                (out / "build.json").write_text("{}")
                for name, value in case.files.items():
                    (root / name).write_text(value)
                if "native" in case.targets:
                    program = out / "program"
                    program.write_text(f"#!{sys.executable}\nimport sys\nfor line in sys.stdin: print(line.split()[1])\n")
                    program.chmod(0o700)
                rows = {}
                for role, kind in (("production", "bigint"), ("installed", "number")):
                    (out / "program.mjs").write_text(
                        f"export function identity(x) {{if(typeof x !== '{kind}') throw Error();return x}}")
                    row = comparison.installed_builds.observe(root, case, None, role)
                    self.assertEqual(row["results"]["web"], "".join(f"{i}\n" for i in range(256)))
                    rows[role] = [row | {"argv": ["gilt", *case.command.split()], "exit": 0,
                                         "stdout": "", "stderr": ""}]
                pinned = rows["production"][0]["pinned_consumer"]
                installed = rows["installed"][0]["pinned_consumer"]
                self.assertEqual(pinned["argv"], installed["argv"])
                self.assertEqual(pinned["exit"], 0)
                self.assertNotEqual(installed["exit"], 0)
                self.assertIn("pinned_consumer", workflows.differences(rows, [case])[0]["fields"])
                current = workflows.reviewed("b" * 64)[entry][1][-1]
                for role in ("production", "installed"):
                    row = comparison.installed_builds.observe(root, current, None, role)
                    self.assertEqual(row["results"]["web"], "".join(f"{i}\n" for i in range(256)))
                    self.assertNotIn("pinned_consumer", row)

    def test_both_compilers_require_the_postcondition_hint(self):
        for entry in ("check FILE", "test FILE", "samples FILE"):
            steps = comparison.installed_workflows.reviewed()[entry][1]
            step, = steps
            row = {"argv": ["gilt", *step.command.split()], "exit": step.code, "stderr": "", "stdout": step.stdout}
            if entry == "samples FILE":
                self.assertFalse(comparison.installed_workflows.matches([row], steps, "production"))
                continue
            shortened = "".join(line for line in step.stdout.splitlines(True) if not line.startswith("  help:"))
            for role in ("production", "installed"):
                self.assertTrue(comparison.installed_workflows.matches([row], steps, role))
                self.assertFalse(comparison.installed_workflows.matches([row | {"stdout": shortened}], steps, role))

    def test_workspace_deadline_includes_partial_lines(self):
        argv = [sys.executable, "-c", "import time; print('{', end='', flush=True); time.sleep(1)"]
        with tempfile.TemporaryDirectory() as work, self.assertRaises(subprocess.TimeoutExpired) as caught:
            comparison.installed_workflows.workspace(argv, Path(work), None, ("edit",), timeout=0.2)
        self.assertEqual(caught.exception.stdout, b"{")

    def test_workspace_mismatch_keeps_the_dependency_edits(self):
        workflows = comparison.installed_workflows
        steps = workflows.reviewed()["workspace MANIFEST (JSONL)"][1]
        with tempfile.TemporaryDirectory() as work:
            tool = Path(work) / "wrong"
            tool.write_text(f"""#!{sys.executable}
import sys
good = '{{"checked":2,"errors":{{}},"typechecked":true,"proved":false}}'
print(good, flush=True)
for edit in sys.stdin:
    print(good, flush=True)
""")
            tool.chmod(0o700)
            rows = workflows.observe(tool, steps)
        self.assertFalse(workflows.matches(rows, steps))
        row, = json.loads(json.dumps(rows))
        self.assertFalse(Path(row["input"]["env"]["HOME"]).exists())
        self.assertEqual((row["exit"], row["stderr"]), (0, ""))
        results = [json.loads(line) for line in row["stdout"].splitlines()]
        self.assertEqual([i for i, pair in enumerate(zip(results, steps[0].stdout, strict=True))
                          if pair[0] != pair[1]], [1])
        self.assertEqual(row["input"]["files"]["b.gilt"], "fn g(x:u8)->u8 { f(x) }")
        self.assertEqual(row["input"]["edits"], [
            {"files": {"a.gilt": "fn other(x:u8)->u8 { x }"}, "stdin": "[0]\n"},
            {"files": {"a.gilt": "fn f(x:u8)->u8 { x }"}, "stdin": "[0]\n"}])

    def test_workspace_must_report_the_import_error_before_repair(self):
        steps = comparison.installed_workflows.reviewed()["workspace MANIFEST (JSONL)"][1]
        good = {"checked": 2, "errors": {}, "typechecked": True, "proved": False}
        bad = good | {"errors": {"1": "unknown function `f`"}, "typechecked": False}
        for middle in (bad, good, bad | {"checked": 1}):
            row = {"argv": ["gilt", "workspace", "modules.json"], "exit": 0, "stderr": "",
                   "stdout": "\n".join(map(json.dumps, [good, middle, good]))}
            self.assertEqual(comparison.installed_workflows.matches([row], steps), middle == bad)

    def test_human_recheck_reports_both_revisions_only_on_success(self):
        workflows = comparison.installed_workflows
        cases = workflows.reviewed()
        cold = "passed: 6 modular checks, 0 cache hits\n"
        repaired = "passed: 6 modular checks, 5 cache hits\n"
        for baseline in ("", " --baseline SOURCE", " --baseline JSON"):
            with self.subTest(baseline=baseline):
                steps = cases["prove SOURCE --modular --recheck SOURCE" + baseline][1]
                rows = [{"argv": ["gilt", *s.command.split()], "exit": s.code, "stderr": s.stderr,
                         "stdout": output} for s, output in zip(steps, ("", "", "", "", cold, cold + repaired))]
                self.assertTrue(workflows.matches(rows, steps))
                for output in ("", cold, repaired, repaired + cold, cold + cold, repaired + repaired,
                               cold + cold + repaired, cold + repaired.replace("5", "6")):
                    self.assertFalse(workflows.matches(rows[:-1] + [rows[-1] | {"stdout": output}], steps), output)

    def test_modular_recheck_needs_clean_and_cached_results(self):
        entry = "prove SOURCE --modular --recheck SOURCE --baseline JSON --json"
        steps = comparison.installed_workflows.reviewed()[entry][1]
        self.assertEqual([s.code for s in steps], [1, 1, 1, 1, 0, 0])
        self.assertIn("prove edit.gilt --modular --baseline trusted.json --json", [s.command for s in steps])
        rows = [{"argv": ["gilt", *s.command.split()], "exit": s.code, "stderr": "",
                 "stdout": json.dumps(s.stdout)} for s in steps]
        self.assertTrue(comparison.installed_workflows.matches(rows, steps))
        for index in (2, 3):
            report = json.loads(rows[index]["stdout"])
            fault, blocked = report["diagnostics"]
            self.assertEqual((fault["start"], fault["end"], fault["counterexample"]), (75, 84, {"x": "255"}))
            self.assertEqual((blocked["start"], blocked["end"], blocked["code"]), (40, 47, "dependency-unverified"))
            self.assertNotIn("counterexample", blocked)
            for diagnostics in ([fault], [fault, fault], [fault, blocked | {"start": 41}],
                                [fault, blocked | {"counterexample": {"x": "255"}}]):
                wrong = rows[index] | {"stdout": json.dumps(report | {"diagnostics": diagnostics})}
                self.assertFalse(comparison.installed_workflows.matches([wrong], [steps[index]]))
        repaired = json.loads(rows[-1]["stdout"])
        self.assertEqual(repaired["cache_hits"], 5)
        rows[-1]["stdout"] = json.dumps(repaired | {"cache_hits": 6})
        self.assertFalse(comparison.installed_workflows.matches(rows, steps))

    def test_trusted_verification_needs_rejection_then_restoration(self):
        entry = "verify [PATH] --edition 1 --trusted-ref REF --jsonl"
        steps = comparison.installed_workflows.reviewed()[entry][1]
        self.assertEqual([s.code for s in steps], [2, 0])
        self.assertIn("trusted input changed: contracts.json", str(steps[0].stdout))
        rows = [{"argv": ["gilt", *s.command.split()], "exit": s.code, "stderr": "",
                 "stdout": "\n".join(map(json.dumps, s.stdout)), "unchanged": True} for s in steps]
        self.assertTrue(comparison.installed_workflows.matches(rows, steps))
        self.assertFalse(comparison.installed_workflows.matches(rows[1:], steps))
        rows[1]["stdout"] = rows[1]["stdout"].replace("trusted-tree", "scope")
        self.assertFalse(comparison.installed_workflows.matches(rows, steps))

    def test_witness_requires_the_specific_input_and_all_256_checks(self):
        entry = "check FILE --json (byte witnesses)"
        steps = comparison.installed_workflows.reviewed()[entry][1]
        self.assertEqual(len(steps), 256)
        rows = [{"argv": ["gilt", *s.command.split()], "exit": 1, "stderr": "",
                 "stdout": json.dumps(s.stdout)} for s in steps]
        self.assertTrue(comparison.installed_workflows.matches(rows, steps))
        self.assertFalse(comparison.installed_workflows.matches(rows[:-1], steps))
        wrong = json.loads(rows[-1]["stdout"])
        self.assertEqual(wrong["diagnostics"][0]["counterexample"], {"x": 255})
        wrong["diagnostics"][0]["counterexample"]["x"] = 254
        rows[-1]["stdout"] = json.dumps(wrong)
        self.assertFalse(comparison.installed_workflows.matches(rows, steps))

    def test_build_routes_require_the_requested_revision_and_targets(self):
        workflows = comparison.installed_workflows.reviewed()
        for prefix, source in (("SOURCE", "identity.gilt --baseline trusted.gilt"),
                               ("--source FILE --trusted-ref REF", "--source src/main.gilt --trusted-ref HEAD^")):
            for flags in ("--target native --target all --emit exe --backend direct",
                          "--target web --target all --emit module"):
                entry = f"build {prefix} {flags} --json"
                case = workflows[entry][1][-1]
                self.assertEqual(case.command, f"build {source} {flags} --out app --json")
                self.assertEqual(case.targets, ("native",) if "exe" in flags else ("web", "wasm"))
                self.assertFalse(comparison.installed_workflows.matches(
                    [{"argv": ["gilt", *case.command.replace("--target all", "").split()]}], [case]))

    def test_project_types_are_not_exhaustive_evidence(self):
        types = {"event": "summary", "schema_version": 2, "command": "check", "status": "passed",
                 "exit": 0, "rerun": ["gilt", "check", "--json", "src/main.gilt"],
                 "results": [{"id": "src/main.gilt", "phase": "types", "status": "passed"}]}
        row = {"argv": types["rerun"], "exit": 0, "stdout": json.dumps(types), "stderr": ""}
        wrong = row | {"argv": ["gilt", "check", "src/main.gilt", "--json"]}
        report = comparison.audit({}, {
            "check --json FILE": {"production": [row], "installed": [row]},
            "check FILE --json (project)": {"production": [wrong], "installed": [wrong]},
        })
        self.assertEqual(report["inventory"]["production"]["check --json FILE"], "passing")
        self.assertEqual(report["inventory"]["production"]["check FILE --json (project)"], "failing")

    def test_build_evidence_requires_the_requested_backend_and_every_byte(self):
        entry = "build SOURCE --baseline JSON --target native --backend direct --json"
        reject, case = comparison.installed_workflows.reviewed()[entry][1]
        digest = "a" * 64
        report = {"source_proof": {"status": "passed"}, "executables_validated": False,
                  "compiler_sha256": "b" * 64,
                  "source_sha256": hashlib.sha256(case.files["identity.gilt"].encode()).hexdigest(),
                  "baseline_sha256": hashlib.sha256(case.files["trusted.json"].encode()).hexdigest(),
                  "artifacts": [{"target": "native", "backend": "direct", "path": "program",
                                 "startup": "passed", "sha256": digest, "abi": "x86_64-linux",
                                 "execution": "not-run", "certificate_replay": "not-run",
                                 "translation_validation": "not-run"}],
                  "execution": "not-run", "certificate_replay": "not-run", "translation_validation": "not-run"}
        output = "".join(f"{i}\n" for i in range(256))
        row = {"argv": ["gilt", *case.command.split()], "exit": 0, "stdout": json.dumps(report),
               "stage_sha256": "b" * 64,
               "stderr": "", "manifest": report, "digests": {"program": digest},
               "results": {"native": output}, "unchanged": True}
        refusal = {"status": "failed", "executables_validated": False, "certificate_replay": "not-run",
                   "execution": "not-run", "translation_validation": "not-run",
                   "source_proof": {"status": "failed", "functions": [], "baseline_sha256": report["baseline_sha256"],
                                    "source_sha256": hashlib.sha256(reject.files["identity.gilt"].encode()).hexdigest(),
                                    "diagnostics": [{"source": "identity.gilt", "message": "contract changed",
                                                     "start": 37, "end": 50, "expression": "(result >= x)"}]}}
        failed = {"argv": row["argv"], "exit": 1, "stdout": json.dumps(refusal), "stderr": "", "unchanged": True}
        self.assertFalse(comparison.installed_workflows.matches([row], [reject, case]))
        for change in ({}, {"results": {"native": output[:-4]}}, {"digests": {}}, {"stage_sha256": "c" * 64},
                       {"stdout": "{}"}, {"argv": row["argv"][:-1]}):
            audit = comparison.audit({}, {entry: {"installed": [failed, row | change]}})
            inventory = audit["inventory"]["standalone"]
            self.assertEqual(inventory[entry], "failing" if change else "passing")
            self.assertEqual(inventory[entry.replace("direct", "c")], "untested")

    def test_protected_timeout_rejections_reach_the_pairing_diagnostic(self):
        report = comparison.audit({})
        for timeout, missing, supplied in (
            ("--translation-timeout-ms", "--require-translation-validation", "--require-replay FILE"),
            ("--replay-timeout-ms", "--require-replay", "--require-translation-validation"),
        ):
            for stream in ("", " --json", " --jsonl"):
                entry = f"--cli-version 2 verify [PATH] {timeout} N{stream}"
                check = report["checks"][report["follow_up"]["rejections"][entry]]
                for term in ("--trusted-ref REF", "--out DIR", "--target native", "--backend direct",
                             supplied, f"{timeout} 1 without {missing}", f"{timeout} requires {missing}",
                             "exit 2", "no new or overwritten output"):
                    self.assertIn(term, check)

    def test_project_build_rejections_preserve_output(self):
        report = comparison.audit({})
        shell = report["blocking"]["shell_retirement"]["standalone"]
        for args in ("without --source", "--source DIRECTORY", "--source UNLISTED",
                     "--source ../src/main.gilt", "--source FILE --source FILE",
                     "--source FILE --baseline FILE", "--source FILE --trusted-ref MISSING",
                     "SOURCE --source FILE", "SOURCE --trusted-ref REF"):
            entry = "reject build " + args
            self.assertEqual(shell[entry], "untested")
            check = report["checks"][report["follow_up"]["standalone"][entry]]
            self.assertIn("exit 2", check)
            self.assertIn("no new or overwritten output", check)
        entry = "build --source FILE --json (missing solver)"
        self.assertEqual(shell[entry], "untested")
        check = report["checks"][report["follow_up"]["standalone"][entry]]
        for term in ("GILT_Z3", "exit 3", "incomplete", "no output directory"):
            self.assertIn(term, check)

    def test_build_deadlines_require_the_matching_check(self):
        report = comparison.audit({})
        promotion = report["blocking"]["default_promotion"]
        shell = report["blocking"]["shell_retirement"]
        replay = "--require-replay FILE --replay-timeout-ms N"
        translation = "--require-translation-validation --translation-timeout-ms N"
        for prefix in ("build FILE", "build FILE --target TARGET ...",
                       "--cli-version 2 build [PATH]", "--cli-version 2 verify [PATH]"):
            streams = ("", " --json", " --jsonl") if "[PATH]" in prefix else ("",)
            for stream in streams:
                for flags in (replay, translation, f"{replay} {translation}",
                              f"--require-replay FILE {translation}", f"{replay} --require-translation-validation"):
                    entry = f"{prefix} {flags}{stream}"
                    self.assertEqual(promotion["production"][entry], "untested")
                    self.assertEqual(entry in shell["production"], prefix.startswith("build FILE"))
                for timeout in ("--translation-timeout-ms N", "--replay-timeout-ms N"):
                    self.assertNotIn(f"{prefix} {timeout}{stream}", promotion["production"])
                    if "--target" not in prefix:
                        invalid = f"{prefix} {timeout}{stream}"
                        self.assertEqual(promotion["rejections"][invalid], "untested")
                        self.assertEqual(invalid in shell["rejections"], prefix == "build FILE")
        for gate in (promotion, shell):
            self.assertEqual(gate["rejections"]["timeout without required check"], "untested")
            self.assertEqual(gate["rejections"]["baseline FILE without --out"], "untested")
            self.assertNotIn("baseline FILE", gate["production"])
        for option in ("", " --pin-dependencies", " --modular", " --pin-dependencies --modular"):
            for stream in ("", " --json"):
                self.assertEqual(promotion["production"][f"baseline FILE --out FILE{option}{stream}"], "untested")

    def test_standalone_build_selections_need_separate_evidence(self):
        shell = comparison.audit({})["blocking"]["shell_retirement"]["standalone"]
        for source in ("SOURCE", "SOURCE --baseline SOURCE", "SOURCE --baseline JSON",
                       "--source FILE", "--source FILE --trusted-ref REF"):
            for route in ("", " --target native", " --target all --emit exe",
                          " --target native --emit exe", " --emit exe"):
                for backend in ("", " --backend c", " --backend direct"):
                    for stream in ("", " --json"):
                        self.assertEqual(shell[f"build {source}{route}{backend}{stream}"], "untested")
            for route in ("web", "wasm", "web --target wasm", "all"):
                for emit in ("", " --emit module"):
                    for stream in ("", " --json"):
                        self.assertEqual(shell[f"build {source} --target {route}{emit}{stream}"], "untested")
            for route in ("native --target web", "native --target wasm", "native --target web --target wasm"):
                self.assertEqual(shell[f"build {source} --target {route} --json"], "untested")
        for invalid in ("SOURCE --target web --backend direct", "--source FILE --emit module",
                        "SOURCE --target all --backend c", "SOURCE --trusted-ref REF"):
            self.assertNotIn(f"build {invalid} --json", shell)

    def test_selected_project_test_matrix_is_independent_of_command_generation(self):
        shell = comparison.audit({})["blocking"]["shell_retirement"]["production"]
        for edition in ("", " --edition 1"):
            for selector in ("", " --exact ID", " --filter TEXT", " --failed"):
                for mode in ("", " --list", " --show-output", " --list --show-output"):
                    for stream in ("", " --json", " --jsonl"):
                        entry = f"test [PATH]{edition}{selector}{mode}{stream}"
                        self.assertEqual(shell[entry], "untested")

    def test_unobserved_inventory_pass_is_invalid(self):
        scope = comparison.inventory()
        scope["production"]["test FILE"] = "passing"
        with patch.object(comparison, "inventory", return_value=scope):
            with self.assertRaisesRegex(ValueError, "untested"):
                comparison.audit({})

    def test_follow_ups_identify_the_fixture_and_expected_observation(self):
        report = comparison.audit({})
        for group, entry, terms in (
            ("production", "test [PATH] --exact ID --show-output --jsonl",
             ("::", "true", "summary")),
            ("production", "test FILE --json", ("255", "example", "span")),
            ("production", "prove FILE --modular --json", ("contract-insufficient", "caller")),
            ("standalone", "prove SOURCE --modular --recheck SOURCE --json", ("clean", "cache")),
            ("standalone", "build --source FILE --trusted-ref REF --json",
             ("src/main.gilt", "parent commit", "build.json")),
            ("standalone", "build SOURCE --target all --emit exe --backend direct --json",
             ("native only", "build.json", "256")),
            ("production", "build FILE --require-replay FILE --replay-timeout-ms N",
             ("certificate", "deadline", "no publication")),
            ("production", "build FILE --target TARGET ... --require-translation-validation",
             ("second", "publish")),
            ("targets", "native staticlib direct", ("link", "256")),
            ("rejections", "web exe", ("--target web", "--emit exe")),
            ("rejections", "exhaustive domain above 65536", ("131072", "verification-limit")),
            ("rejections", "conflicting test selectors", ("--exact", "--failed")),
            ("production", "bench [PATH] --exact ID --json", ("identity", "negation")),
            ("production", "store DIR read (JSON)", ("balance", "unchanged")),
        ):
            task = report["follow_up"][group][entry]
            for term in terms:
                self.assertIn(term, report["checks"][task])

    def test_retirement_classification_cannot_silently_drop_or_add_a_case(self):
        for entry in ("test FILE", "test [PATH] --exact ID --show-output --jsonl",
                      "native exe direct", "web exe", "verify [PATH] --modular"):
            with patch.object(comparison, "SHARED", comparison.SHARED ^ {entry}):
                with self.assertRaisesRegex(ValueError, "retirement"):
                    comparison.audit({})

    def test_one_outstanding_result_blocks_only_its_decisions(self):
        scope = comparison.inventory()
        for rows in scope.values():
            rows.update(dict.fromkeys(rows, "passing"))
        empty = {"shell_retirement": {}, "default_promotion": {}}
        self.assertEqual(comparison.blockers(scope), empty)
        for group, entry, gates in (
            ("standalone", "prove SOURCE --modular --recheck SOURCE --json", ["shell_retirement"]),
            ("production", "verify [PATH] --modular --json", ["default_promotion"]),
            ("production", "test [PATH] --exact ID --show-output --jsonl", list(empty)),
            ("targets", "native exe direct", list(empty)),
            ("rejections", "web exe", list(empty)),
        ):
            for status in ("untested", "failing"):
                scope[group][entry] = status
                expected = empty | {gate: {group: {entry: status}} for gate in gates}
                self.assertEqual(comparison.blockers(scope), expected)
                for gate in empty:
                    self.assertEqual(comparison.exit_status({"blocking": expected}, gate), int(gate in gates))
            scope[group][entry] = "passing"

    def test_boundary_comparison_does_not_cover_other_file_checks(self):
        command = "check boundary.gilt --json"
        code, result = comparison.CHECKS[command]
        observation = {"argv": ["gilt", *command.split()], "exit": code,
                       "stdout": json.dumps(result), "stderr": ""}
        report = comparison.audit({command: dict.fromkeys(("production", "installed"), observation)})
        for gate in report["blocking"].values():
            self.assertNotIn("check FILE --json", gate["production"])
            for entry in ("check --json FILE", "check FILE (repaired identity)",
                          "check FILE --json (arithmetic)", "check FILE --json (byte witnesses)",
                          "check FILE --json (domains)", "check FILE --json (project)"):
                self.assertEqual(gate["production"][entry], "untested")
            self.assertEqual(gate["rejections"]["unsupported exhaustive domain"], "untested")
        for entry in ("check FILE (arithmetic budget exhausted)", "check FILE (i8 and invalid i7)"):
            self.assertEqual(report["blocking"]["shell_retirement"]["standalone"][entry], "untested")

    def test_signed_identity_requires_both_observations(self):
        entry = "check FILE (i8 and invalid i7)"
        rows = [
            {"argv": ["gilt", "check", "signed.gilt"], "exit": 0, "stderr": "",
             "stdout": "f: verified (256 admitted inputs / 256 total)\npassed; 0 tests passed\n"},
            {"argv": ["gilt", "check", "invalid.gilt"], "exit": 2, "stdout": "",
             "stderr": "gilt: invalid.gilt: invalid parameter type at bytes 7..9: i7\n"},
        ]
        for observations, status in [(rows, "passing"), (rows[:1], "failing"),
                                     ([rows[0] | {"stdout": ""}, rows[1]], "failing"),
                                     ([rows[0], rows[1] | {"exit": 0}], "failing")]:
            report = comparison.audit({}, {entry: {"installed": observations}})
            self.assertEqual(report["inventory"]["standalone"][entry], status)
            self.assertNotIn("standalone", report["blocking"]["default_promotion"])

    def test_interruption_needs_signal_and_unchanged_files(self):
        entry = "interrupted publication"
        row = {"argv": ["gilt", "build", "identity.gilt", "--baseline", "trusted.gilt",
                        "--target", "native", "--target", "web", "--out", "app"],
               "exit": -15, "stdout": "", "stderr": "", "unchanged": True, "web_started": True}
        for change in ({}, {"exit": 2}, {"unchanged": False}, {"web_started": False}):
            report = comparison.audit({}, {entry: {"installed": [row | change]}})
            self.assertEqual(report["inventory"]["standalone"][entry], "failing" if change else "passing")

    def test_selected_stream_needs_both_compilers_and_unchanged_retry_state(self):
        entry = "test [PATH] --exact ID --list --show-output --jsonl"
        args = "test . --exact tests/a.gilt::one --list --show-output --jsonl".split()
        events = [
            {"event": "result", "schema_version": 2, "result": {
                "status": "listed", "phase": "test", "id": "tests/a.gilt::one"}},
            {"event": "result", "schema_version": 2, "result": {
                "status": "counted", "phase": "selection", "id": "test", "selected": 1,
                "filtered": 1, "detail": "1 selected, 1 filtered out"}},
            {"event": "summary", "schema_version": 2, "command": "test", "exit": 0,
             "status": "passed", "rerun": ["gilt", *args]},
        ]
        row = {"argv": ["gilt", *args], "exit": 0, "stdout": "\n".join(map(json.dumps, events)),
               "stderr": "", "retry": None}
        for installed in ([row], [], [row | {"retry": []}], [row | {"stdout": json.dumps(events)}]):
            report = comparison.audit({}, {entry: {"production": [row], "installed": installed}})
            for gaps in report["blocking"].values():
                self.assertEqual(entry in gaps["production"], installed != [row])
                self.assertEqual(gaps["production"][entry.removesuffix(" --jsonl")], "untested")

    def test_listing_rejects_a_null_retry_file(self):
        workflows = comparison.installed_workflows
        step, = workflows.reviewed()["test [PATH] --list"][1]
        with tempfile.TemporaryDirectory() as work:
            tool = Path(work) / "list"
            tool.write_text(f"""#!{sys.executable}
from pathlib import Path
Path(".gilt").mkdir()
Path(".gilt/failed.json").write_text("null")
print({step.stdout!r}, end="")
""")
            tool.chmod(0o700)
            rows = workflows.observe(tool, [step])
        self.assertFalse(workflows.matches(rows, [step]))

    def test_driver_workflows_require_separate_evidence(self):
        report = comparison.audit({})
        shell = report["blocking"]["shell_retirement"]
        promotion = report["blocking"]["default_promotion"]
        for entry in ("test FILE", "test FILE --json", "test [PATH] --exact ID --show-output --jsonl",
                      "test [PATH] --failed --show-output", "prove FILE --modular --json",
                      "build FILE --require-translation-validation",
                      "build FILE --target TARGET ... --require-translation-validation"):
            self.assertEqual(shell["production"][entry], "untested")
            self.assertEqual(promotion["production"][entry], "untested")
        self.assertEqual(shell["standalone"]["prove SOURCE --modular --recheck SOURCE --json"],
                         "untested")
        for mode in ("", " --modular", " --modular --recheck SOURCE"):
            for baseline in ("SOURCE", "JSON"):
                for stream in ("", " --json"):
                    entry = f"prove SOURCE{mode} --baseline {baseline}{stream}"
                    self.assertEqual(shell["standalone"][entry], "untested")
                    check = report["checks"][report["follow_up"]["standalone"][entry]]
                    self.assertIn("mismatch", check)
                    if "--recheck" in mode:
                        self.assertIn("clean proof", check)
        self.assertEqual(shell["production"]["verify [PATH] --edition 1 --trusted-ref REF --jsonl"],
                         "untested")
        for obsolete in ("reject exhaustive test FILE", "reject --require-translation-validation",
                         "reject --require-replay"):
            self.assertNotIn(obsolete, report["inventory"]["standalone"])

    def test_selected_streams_and_build_routes_need_their_own_results(self):
        audit = comparison.audit({})
        shell = audit["blocking"]["shell_retirement"]
        promotion = audit["blocking"]["default_promotion"]
        self.assertEqual(shell["production"]["test [PATH] --exact ID --jsonl"], "untested")
        self.assertEqual(shell["standalone"]["build --source FILE --backend direct --json"],
                         "untested")
        self.assertEqual(promotion["production"]["verify [PATH] --modular --json"], "untested")
        self.assertNotIn("verify [PATH] --modular --json", shell["production"])
        self.assertNotIn("standalone", promotion)

    def test_retirement_rejects_installed_shell_before_running_commands(self):
        with tempfile.TemporaryDirectory() as work:
            root = Path(work)
            driver = root / "gilt-driver"
            driver.write_text('#!/bin/sh\ntouch "${0%/*}/called"\nexit 1\n')
            driver.chmod(0o700)
            digest = hashlib.sha256(driver.read_bytes()).hexdigest()
            shell = root / "gilt"
            for dangling in (False, True):
                with self.subTest(dangling=dangling):
                    if dangling:
                        shell.symlink_to("missing")
                    else:
                        shell.touch()
                    result = subprocess.run(
                        [sys.executable, comparison.__file__, driver, driver, "--sha256", digest,
                         "--current-checkout", "--require", "shell_retirement", "--out", f"report-{dangling}"],
                        cwd=root, capture_output=True, text=True,
                    )
                    shell.unlink()
                    self.assertEqual(result.returncode, 2, result)
                    self.assertIn("unexpected installed shell", result.stderr)
                    self.assertFalse((root / "called").exists())
                    self.assertFalse((root / f"report-{dangling}").exists())

    def test_comparison_exit_covers_only_requested_scope(self):
        with tempfile.TemporaryDirectory() as work:
            root = Path(work)
            tool = root / "fixture"
            commands = "".join(
                f"{shlex.quote(command)}) printf '%s\\n' {shlex.quote(json.dumps(result))}; exit {code};;\n"
                for command, (code, result) in comparison.CHECKS.items())
            tool.write_text('#!/bin/sh\ncase "$*" in\n' + commands + '*) exit 2;;\nesac\n')
            tool.chmod(0o700)
            digest = hashlib.sha256(tool.read_bytes()).hexdigest()
            for gate in ("", "shell_retirement", "default_promotion"):
                output = root / (gate or "comparison")
                args = [sys.executable, comparison.__file__, tool, tool, "--sha256", digest,
                        "--current-checkout", "--out", output]
                if gate:
                    args.extend(["--require", gate])
                result = subprocess.run(args, cwd=root, capture_output=True)
                self.assertEqual(result.returncode, int(bool(gate)), result.stderr)
                report = json.loads(output.read_text())
                self.assertEqual(report["inventory"]["production"]["check FILE --json"], "passing")
                self.assertEqual(report["inventory"]["production"]["check FILE"], "failing" if gate else "untested")
                if gate:
                    self.assertEqual(report["inventory"]["production"]["test [PATH] --jsonl"], "failing")

    def test_claimed_pass_without_observations_is_not_evidence(self):
        report = comparison.audit({"check boundary.gilt --json": {"status": "passing"}})
        self.assertIn("check FILE --json", report["blocking"]["default_promotion"]["production"])

    def test_release_checks_need_installed_observations(self):
        report = comparison.audit({})
        for request in ("package api [PROJECT]", "package baseline [PROJECT] --store DIR",
                        "package diff [PROJECT] --store DIR", "package bump [PROJECT] --store DIR",
                        "package publish [PROJECT] --store DIR",
                        "package consumer [PROJECT] --store DIR --workspace MODULES.json --locked VERSION --baseline TRUSTED.gilt",
                        "docs [PROJECT]", "docs [PROJECT] --store DIR"):
            for suffix in ("", " --json"):
                self.assertEqual(report["inventory"]["standalone"][request + suffix], "untested")
        for suffix in (" --check", " --json --check", " --open", " --include PROJECT"):
            self.assertEqual(report["inventory"]["standalone"]["docs [PROJECT]" + suffix], "untested")

    def test_installed_package_diff_requires_a_lost_input(self):
        workflows = comparison.installed_workflows
        step = workflows.reviewed()["package diff [PROJECT] --store DIR --json"][1][-1]
        for value in (30, 31, 50, 51):
            change = {"id": "main.identity", "witness": {"allowed_by": "old", "inputs": {"x": str(value)}}}
            result = {"schema_version": 1, "bump": "major", "minimum_version": "2.0.0", "changes": [change]}
            row = {"argv": ["gilt", "package", "diff", "shop", "--store", "store", "--json"],
                   "exit": 0, "stdout": json.dumps(result), "stderr": "", "unchanged": True}
            self.assertEqual(workflows.matches([row], [step]), value in (31, 50))

    def test_review_covers_each_inventory_entry_in_both_directions(self):
        report = comparison.audit({})
        for group, rows in report["inventory"].items():
            self.assertEqual(set(rows), set(report["follow_up"][group]))
            for task in report["follow_up"][group].values():
                self.assertTrue(report["checks"][task])
            for added in (True, False):
                scope = comparison.inventory()
                if added:
                    scope[group]["unreviewed"] = "untested"
                else:
                    scope[group].pop(next(iter(rows)))
                with patch.object(comparison, "inventory", return_value=scope):
                    with self.assertRaisesRegex(ValueError, group):
                        comparison.audit({})

    def test_passing_json_checks_leave_other_formats_and_workflows_open(self):
        cases = {}
        for command, (code, expected) in comparison.CHECKS.items():
            result = {"exit": code, "stdout": json.dumps(expected), "stderr": "",
                      "argv": ["gilt", *command.split()]}
            cases[command] = {"production": result, "installed": result}
        audit = comparison.audit(cases)
        self.assertEqual(audit["blocking"]["default_promotion"]["production"]
                         ["check FILE"], "untested")
        self.assertNotIn("check FILE --json", audit["blocking"]["default_promotion"]["production"])
        self.assertIn("check [PATH] --jsonl", audit["blocking"]["shell_retirement"]["production"])
        self.assertIn("rebuild OUTPUT", audit["blocking"]["shell_retirement"]["standalone"])
        self.assertIn("web exe", audit["blocking"]["default_promotion"]["rejections"])
        self.assertIn("native sharedlib direct", audit["blocking"]["default_promotion"]["targets"])
        self.assertEqual(audit["reviewed_tests"]["check FILE --json"],
                         {"case": "check boundary.gilt --json", "ticket": "09"})
        self.assertEqual(audit["reviewed_tests"]["test FILE --json"],
                         {"case": "test boundary.gilt --json", "ticket": "10"})
        for gate in audit["blocking"].values():
            self.assertNotIn("test FILE --json", gate["production"])
            for entry in ("test FILE --json (passing example)", "test FILE --json (repaired identity)"):
                self.assertEqual(gate["production"][entry], "untested")
        command = "check boundary.gilt --json"
        cases[command]["installed"] = cases[command]["installed"] | {"stdout": "{}", "matches": True}
        failed = comparison.audit(cases)
        self.assertEqual(failed["blocking"]["shell_retirement"]["production"]["check FILE --json"],
                         "failing")
        self.assertEqual(failed["blocking"]["default_promotion"]["production"]["check FILE --json"],
                         "failing")
        self.assertEqual(failed["inventory"]["production"]["check FILE --edition 1 --json"],
                         "passing")
