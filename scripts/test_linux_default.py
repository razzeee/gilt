import base64
import hashlib
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

import compare_installed
import linux_default


def web_report(driver="/c/gilt-driver", stage="c" * 64, digest=compare_installed.PRODUCTION_SHA256):
    builds = compare_installed.installed_builds
    entry = "web module javascript"
    changed, missing, step = compare_installed.installed_workflows.reviewed(digest)[entry][1]
    rows = {}
    output = "".join(f"{i}\n" for i in range(256))
    for role, binary in (("production", "/bin/reference"), ("installed", driver)):
        installed = role == "installed"
        idle = dict(execution="not-run", translation_validation="not-run", certificate_replay="not-run")
        artifact = dict(idle, target="web", backend="javascript", path="program.mjs",
                        sha256="d" * 64, abi="es-module")
        manifest = dict(idle, artifacts=[artifact], source_proof={"status": "passed"},
                        source_sha256=hashlib.sha256(step.files["identity.gilt"].encode()).hexdigest(),
                        baseline_sha256=hashlib.sha256(step.files["trusted.json"].encode()).hexdigest(),
                        executables_validated=False)
        if installed:
            manifest.update(compiler_sha256=stage)
            artifact.update(abi="gilt-js-v2", emit="module", startup="passed")
        else:
            manifest.update(targets=["web"])
        row = dict(argv=[binary, *step.command.split()], exit=0, manifest=manifest,
                   input=dict(files=step.files, edits=[], env={"HOME": "/work", "TMPDIR": "/work",
                                                               "PATH": "/bin", "LC_ALL": "C"}),
                   stdout=builds.human(step) if installed else json.dumps(manifest),
                   stderr="" if installed else "targets: web\n", unchanged=True,
                   results={"web": output}, digests={"program.mjs": "d" * 64},
                   pinned_consumer=dict(argv=builds.web_caller(pinned=True), exit=int(installed),
                                        stdout="" if installed else output,
                                        stderr="wrong byte ABI" if installed else ""))
        if installed:
            row.update(stage_sha256=stage)
        rows[role] = []
        for refusal in (changed, missing):
            env = refusal.env if installed else refusal.reference_env or refusal.env
            inputs = dict(row["input"], files=refusal.files, env=row["input"]["env"] | env)
            stdout = ""
            if not installed and refusal is changed:
                stdout = json.dumps(dict(status="failed", functions=[],
                    diagnostics=[compare_installed.installed_workflows.installed_proofs.changed_contract(
                        "identity", 37, 50)], baseline_sha256=manifest["baseline_sha256"],
                    source_sha256=hashlib.sha256(changed.files["identity.gilt"].encode()).hexdigest()))
            rows[role].append(dict(argv=row["argv"], exit=refusal.code, input=inputs, unchanged=True,
                                   stdout=stdout, stderr=refusal.stderr if installed else refusal.reference[2]))
        rows[role].append(row)
    workflows = {entry: rows}
    return dict(production_revision=compare_installed.REVISION, production_sha256=digest,
                input=compare_installed.SOURCE, cases={}, workflows=workflows,
                **compare_installed.audit({}, workflows, digest))


class LinuxDefault(unittest.TestCase):
    def test_direct_rebuild_requires_an_absent_c_compiler(self):
        entry = "rebuild OUTPUT --backend direct"
        env = dict(HOME="/work", TMPDIR="/work", PATH="/bin", LC_ALL="C", CC="/work/absent-cc")
        files = dict.fromkeys(("compiler", "gilt-driver", "driver", "lower"), "b" * 64)
        bootstrap = Path(__file__).resolve().parents[1] / "bootstrap"
        for name in ("compiler.in", "scan.in", "byte_classes.in", "operator_pairs.in", "precedence.in"):
            files[name] = hashlib.sha256((bootstrap / name).read_bytes()).hexdigest()
        generations = [
            dict(argv=[driver, "rebuild", name, "--backend", "direct"], files=files,
                 exit=0, stdout="passed: 16 solver checks\n", stderr="")
            for driver, name in (("/direct/gilt-driver", "first"), ("/work/first/gilt-driver", "second"))]
        row = dict(argv=generations[0]["argv"], generations=generations, first_removed=True,
                   input=dict(env=env, files={"identity.gilt": compare_installed.installed_builds.IDENTITY}),
                   relocated=dict(argv=["/work/moved/gilt-driver", "check", "identity.gilt"], exit=0,
                                  stdout="identity: verified (256 admitted inputs / 256 total)\n"
                                         "passed; 0 tests passed\n", stderr=""))
        workflows = {entry: {"installed": [row]}}
        report = dict(production_revision=compare_installed.REVISION,
                      production_sha256="a" * 64, input=compare_installed.SOURCE,
                      cases={}, workflows=workflows, **compare_installed.audit({}, workflows, "a" * 64))
        gaps = linux_default.comparison_gaps(report, "a" * 64)
        self.assertNotIn(entry, gaps["shell_retirement"]["standalone"])
        del env["CC"]
        for change in ({}, {"CC": "/bin/cc"}, {"CC": "/other/absent-cc"}):
            with self.subTest(change=change), self.assertRaises(ValueError):
                env.update(change)
                linux_default.comparison_gaps(report, "a" * 64)

    def test_required_builds_must_identify_the_relocated_stage(self):
        for entry in ("build FILE --require-translation-validation", "build FILE --require-replay FILE"):
            report = self.required_report(entry)
            row = report["workflows"][entry]["installed"][-1]
            row.update(exit=0, stderr="", manifest={"compiler_sha256": "c" * 64}, digests={}, results={})
            route = dict(driver=row["argv"][0], stage_sha256="c" * 64)
            linux_default.comparison_gaps(report, "a" * 64, route)
            for manifest in ({}, {"compiler_sha256": "invalid"}, {"compiler_sha256": "a" * 64}):
                row["manifest"] = manifest
                with self.subTest(entry=entry, manifest=manifest), self.assertRaises(ValueError):
                    linux_default.comparison_gaps(report, "a" * 64, route)

    def required_report(self, entry):
        fixtures = compare_installed.installed_workflows
        steps = fixtures.reviewed("a" * 64)[entry][1]
        observations = {"production": [], "installed": []}
        with tempfile.TemporaryDirectory() as work:
            stage = Path(work) / "stage"
            stage.mkdir()
            for name in ("gilt-driver", "elf", "driver", "compiler"):
                (stage / name).touch()
            for role, rows in observations.items():
                for step in steps:
                    env = dict(HOME=work, TMPDIR=work, PATH="/bin", LC_ALL="C",
                               GILT_TRANSLATION_CHECKER="/reference", GILT_REPLAY_PRODUCER_SHA256="a" * 64)
                    inputs = dict(files=dict(step.files), edits=[], outcome=step.outcome, env=env | step.env)
                    driver = "/reference" if role == "production" else str(stage / "gilt-driver")
                    if step.outcome == "fault":
                        if role == "installed":
                            driver = fixtures.installed_gates.faulty_emitter(driver, Path(work), inputs)
                        else:
                            inputs["files_base64"] = {"faulty": base64.b64encode(b"\xb8\xd4\0\0\0").decode()}
                            inputs["modes"] = {"faulty": 0o644}
                    rows.append(dict(input=inputs, argv=[driver, *fixtures.command_for(step, role).split()],
                                     exit=2, stdout="", stderr="failed", unchanged=True))
                    if role == "installed" and step.outcome in ("translation", "replay"):
                        rows[-1]["stage_sha256"] = "c" * 64
        workflows = {entry: observations}
        return dict(production_revision=compare_installed.REVISION,
                    production_sha256="a" * 64, input=compare_installed.SOURCE,
                    cases={}, workflows=workflows, **compare_installed.audit({}, workflows, "a" * 64))

    def test_fault_control_cannot_redirect_ordinary_driver_observations(self):
        entry = "build FILE --require-translation-validation"
        report = self.required_report(entry)
        gaps = linux_default.comparison_gaps(report, "a" * 64)
        self.assertEqual(gaps["shell_retirement"]["production"][entry], "failing")
        fault, ordinary = report["workflows"][entry]["installed"]
        ordinary["argv"][0] = fault["argv"][0]
        with self.assertRaises(ValueError):
            linux_default.comparison_gaps(report, "a" * 64)

    def test_bigint_consumer_failure_blocks_only_promotion_but_missing_probe_is_invalid(self):
        report = web_report()
        entry = "web module javascript"
        gaps = linux_default.comparison_gaps(report, compare_installed.PRODUCTION_SHA256)
        self.assertNotIn(entry, gaps["shell_retirement"]["targets"])
        self.assertEqual(gaps["default_promotion"]["targets"][entry], "incompatible")
        row = report["workflows"][entry]["installed"][-1]
        probe = row.pop("pinned_consumer")
        with self.assertRaises(ValueError):
            linux_default.comparison_gaps(report, compare_installed.PRODUCTION_SHA256)
        for change in ({"exit": False}, {"skipped": True}, {"argv": ["node"]}, {"exit": None}):
            row["pinned_consumer"] = probe | change
            with self.subTest(change=change), self.assertRaises(ValueError):
                linux_default.comparison_gaps(report, compare_installed.PRODUCTION_SHA256)

    def test_exact_workflow_needs_both_compilers_and_a_real_exit_code(self):
        entry = "check FILE (repaired identity)"
        files = compare_installed.installed_workflows.reviewed()[entry][1][0].files
        rows = {tool: [{"argv": [f"/{tool}/gilt-driver", "check", "repaired.gilt"], "exit": 0, "stderr": "",
                        "input": dict(files=files, edits=[], env={"HOME": "/work", "TMPDIR": "/work",
                                                                "PATH": "/bin", "LC_ALL": "C"}),
                        "stdout": "identity: verified (256 admitted inputs / 256 total)\n"
                                  "passed; 0 tests passed\n"}] for tool in ("installed", "production")}
        workflows = {entry: rows}
        digest = "a" * 64
        report = dict(production_revision=compare_installed.REVISION,
                      production_sha256=digest, input=compare_installed.SOURCE,
                      cases={}, workflows=workflows, **compare_installed.audit({}, workflows, digest))
        gaps = linux_default.comparison_gaps(report, digest)
        for decision in ("shell_retirement", "default_promotion"):
            self.assertNotIn(entry, gaps[decision]["production"])
        for suffix in ("", " --json"):
            self.assertEqual(gaps["shell_retirement"]["standalone"][
                "preview FILE --workspace MODULES.json" + suffix], "untested")
        self.assertNotIn("standalone", gaps["default_promotion"])
        installed = rows["installed"][0]
        for change in ({"exit": False}, {"skipped": True}, {"stdout": ""}, {"argv": ["gilt", "check"]},
                       {"argv": rows["production"][0]["argv"]}):
            with self.subTest(change=change), self.assertRaises(ValueError):
                rows["installed"] = [installed | change]
                linux_default.comparison_gaps(report, digest)
        del rows["installed"]
        with self.assertRaises(ValueError):
            linux_default.comparison_gaps(report, digest)

    def test_replay_rejects_a_passing_summary_after_output_changes(self):
        command = "check boundary.gilt --edition 1 --json"
        code, expected = compare_installed.CHECKS[command]
        cases = {command: {"status": "passing", **{
            tool: {"argv": [f"/{tool}/gilt-driver", *command.split()], "exit": code, "stderr": "",
                   "stdout": json.dumps(expected), "matches": True}
            for tool in ("installed", "production")}}}
        digest = "a" * 64
        report = dict(production_revision=compare_installed.REVISION,
                      production_sha256=digest, input=compare_installed.SOURCE,
                      cases=cases, workflows={}, **compare_installed.audit(cases, {}, digest))
        gaps = linux_default.comparison_gaps(report, digest)["default_promotion"]
        self.assertNotIn("check FILE --edition 1 --json", gaps["production"])
        self.assertEqual(gaps["production"]["skills"], "untested")
        for field in ("checks", "follow_up", "reviewed_tests", "inventory", "promotion", "blocking"):
            with self.subTest(field=field), self.assertRaisesRegex(ValueError, field):
                linux_default.comparison_gaps(dict(report, **{field: {}}), digest)
        cases[command]["installed"]["stdout"] = '{"status":"failed",' + json.dumps(expected)[1:]
        with self.assertRaises(ValueError):
            linux_default.comparison_gaps(report, digest)
        cases[command]["installed"]["stdout"] = "{}"
        with self.assertRaisesRegex(ValueError, "check boundary.gilt"):
            linux_default.comparison_gaps(report, digest)

    def test_preview_cannot_reuse_repaired_input_for_the_broken_dependency(self):
        entry = "preview FILE --workspace MODULES.json --json"
        steps = compare_installed.installed_workflows.reviewed()[entry][1]
        rows = [dict(argv=["/c/gilt-driver", *step.command.split()], exit=step.code,
                     stdout=json.dumps(step.stdout), stderr="", unchanged=True,
                     input=dict(files=step.files, edits=[], env={"HOME": "/work", "TMPDIR": "/work",
                                                                "PATH": "/bin", "LC_ALL": "C"}))
                for step in steps]
        workflows = {entry: {"installed": rows}}
        report = dict(production_revision=compare_installed.REVISION,
                      production_sha256="a" * 64, input=compare_installed.SOURCE,
                      cases={}, workflows=workflows, **compare_installed.audit({}, workflows, "a" * 64))
        gaps = linux_default.comparison_gaps(report, "a" * 64)
        self.assertNotIn(entry, gaps["shell_retirement"]["standalone"])
        original = rows[0]["input"]
        for inputs in (rows[1]["input"], original | {"skipped": True}):
            rows[0]["input"] = inputs
            with self.assertRaises(ValueError):
                linux_default.comparison_gaps(report, "a" * 64)

    def test_interruption_needs_the_node_probe_that_signals_the_driver(self):
        entry = "interrupted publication"
        step, = compare_installed.installed_workflows.reviewed()[entry][1]
        inputs = dict(files=step.files | {"node": "exit 0"}, edits=[],
                      env={"HOME": "/work", "TMPDIR": "/work", "PATH": "/work:/bin", "LC_ALL": "C"})
        row = dict(input=inputs, argv=["/c/gilt-driver", *step.command.split()], exit=-15,
                   stdout="", stderr="", unchanged=True, web_started=True)
        workflows = {entry: {"installed": [row]}}
        report = dict(production_revision=compare_installed.REVISION,
                      production_sha256="a" * 64, input=compare_installed.SOURCE,
                      cases={}, workflows=workflows, **compare_installed.audit({}, workflows, "a" * 64))
        with self.assertRaises(ValueError):
            linux_default.comparison_gaps(report, "a" * 64)

    def test_each_job_needs_a_distinct_passing_artifact_for_this_release(self):
        with tempfile.TemporaryDirectory() as work:
            root = Path(work)
            jobs = {}
            for name in ("bootstrap", "check", "clean_trial", "c", "direct"):
                artifact = name.encode()
                (root / (name + (".json" if name in ("c", "direct") else ".log"))).write_bytes(artifact)
                jobs[name] = {"status": "passed", "sha256": hashlib.sha256(artifact).hexdigest()}
            for name in ("c", "direct"):
                jobs[name].update(backend=name, driver=f"/{name}/gilt-driver",
                                  stage_sha256=name[0] * 64, shell_absent=True)
            revision = "a" * 40
            record = dict(host="x86_64-unknown-linux-gnu", revision=revision,
                          archive_sha256="b" * 64, results=jobs)

            def blockers():
                return linux_default.artifact_blockers(root, record, revision, "b" * 64)

            self.assertEqual(blockers(), {})
            direct = jobs["direct"]
            for change in ({"backend": "c"}, {"driver": jobs["c"]["driver"]},
                           {"driver": "/c/../direct/gilt-driver"}, {"driver": "/direct/gilt"},
                           {"stage_sha256": jobs["c"]["stage_sha256"]}, {"stage_sha256": "x" * 64},
                           {"shell_absent": 1}, {"skipped": False}):
                with self.subTest(change=change):
                    jobs["direct"] = direct | change
                    self.assertIn("direct", blockers())
            jobs["direct"] = direct
            for name, result in jobs.items():
                for status in ("failed", "skipped", None):
                    with self.subTest(name=name, status=status):
                        result["status"] = status
                        self.assertIn(name, blockers())
                result["status"] = "passed"
            record["revision"] = "c" * 40
            self.assertIn("revision", blockers())
            record["revision"] = revision
            record["archive_sha256"] = "d" * 64
            self.assertIn("archive_sha256", blockers())
            record["archive_sha256"] = "b" * 64
            (root / "c.json").unlink()
            (root / "direct.json").write_text("stale")
            jobs["check"] = jobs["bootstrap"]
            (root / "check.log").write_text("bootstrap")
            del jobs["clean_trial"]
            self.assertTrue({"c", "direct", "check", "clean_trial"} <= blockers().keys())

    def test_driver_record_must_match_every_observed_route_and_build(self):
        report = web_report()
        route = dict(backend="c", driver="/c/gilt-driver", stage_sha256="c" * 64, shell_absent=True)
        linux_default.comparison_gaps(report, compare_installed.PRODUCTION_SHA256, route)
        for change in ({"driver": "/other/gilt-driver"}, {"stage_sha256": "f" * 64}):
            with self.subTest(change=change), self.assertRaises(ValueError):
                linux_default.comparison_gaps(report, compare_installed.PRODUCTION_SHA256, route | change)
        rows = report["workflows"]["web module javascript"]["installed"]
        manifest = rows[-1]["manifest"]
        for change in ({}, {"compiler_sha256": "d" * 64}):
            altered = manifest.copy()
            del altered["compiler_sha256"]
            rows[-1]["manifest"] = altered | change
            with self.subTest(change=change), self.assertRaises(ValueError):
                linux_default.comparison_gaps(report, compare_installed.PRODUCTION_SHA256, route)
        rows[-1]["manifest"] = manifest
        row = rows[0]
        for change in ({"argv": ["/other/gilt-driver", *row["argv"][1:]]},
                       {"input": dict(row["input"], files={})}, {"exit": True},
                       {"success": False}, {"input": None}):
            with self.subTest(change=change), self.assertRaises(ValueError):
                rows[0] = row | change
                linux_default.comparison_gaps(report, compare_installed.PRODUCTION_SHA256, route)

    def test_missing_evidence_keeps_the_current_default(self):
        with tempfile.TemporaryDirectory() as work:
            result = subprocess.run(
                [sys.executable, Path(__file__).with_name("linux_default.py"), work,
                 "--sha256", compare_installed.PRODUCTION_SHA256], text=True, capture_output=True)
        self.assertEqual(result.returncode, 1, result.stderr)
        decision = json.loads(result.stdout)
        self.assertEqual(decision["decision"], "NO SWITCH")
        self.assertEqual(decision["inventory_revision"], compare_installed.REVISION)
        for item in ("c", "direct", "bootstrap", "check", "clean_trial", "rollback",
                     "dependencies", "inventory_review"):
            self.assertIn(item, decision["blockers"])
        self.assertNotIn("performance", decision["blockers"])

    def test_cli_binds_each_report_to_the_runner_even_when_report_hashes_differ(self):
        with tempfile.TemporaryDirectory() as work:
            root = Path(work)
            script = Path(__file__).with_name("linux_default.py")
            digest = compare_installed.PRODUCTION_SHA256
            revision = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=script.parent,
                                               text=True).strip()
            jobs = {}
            for name in ("bootstrap", "check", "clean_trial"):
                (root / f"{name}.log").write_text(name)
                jobs[name] = dict(status="passed", sha256=hashlib.sha256(name.encode()).hexdigest())
            record = dict(host="x86_64-unknown-linux-gnu", revision=revision,
                          archive_sha256="b" * 64, results=jobs)

            def run():
                raw = json.dumps(record).encode()
                (root / "results.json").write_bytes(raw)
                result = subprocess.run([sys.executable, script, root, "--sha256", digest,
                                         "--archive-sha256", "b" * 64,
                                         "--record-sha256", hashlib.sha256(raw).hexdigest()],
                                        text=True, capture_output=True)
                self.assertEqual(result.returncode, 1, result.stderr)
                decision = json.loads(result.stdout)
                self.assertEqual(decision["decision"], "NO SWITCH")
                return decision["blockers"]

            for backend in ("c", "direct"):
                raw = json.dumps(web_report(digest=digest), indent=len(backend)).encode()
                (root / f"{backend}.json").write_bytes(raw)
                jobs[backend] = dict(status="passed", sha256=hashlib.sha256(raw).hexdigest(),
                                     backend=backend, shell_absent=True, driver=f"/{backend}/gilt-driver",
                                     stage_sha256=backend[0] * 64)
            blockers = run()
            self.assertIn("recorded stage", blockers["direct"])
            reports = blockers["comparisons"]
            for name in ("c", "direct"):
                self.assertIn("standalone", reports[name]["shell_retirement"])
                self.assertEqual(reports[name]["default_promotion"]["targets"]["web module javascript"],
                                 "incompatible")
            raw = json.dumps(web_report("/direct/gilt-driver", "d" * 64, digest)).encode()
            (root / "direct.json").write_bytes(raw)
            self.assertIn("direct", run())
            jobs["direct"]["sha256"] = hashlib.sha256(raw).hexdigest()
            self.assertIn("shell retirement", run()["direct"])
            jobs["direct"]["status"] = "skipped"
            self.assertIn("skipped", run()["direct"])
            jobs["direct"]["status"] = "passed"
            for raw in (b'{"cases": {}, "cases": {}}', b'[]', b'null', b'{'):
                (root / "direct.json").write_bytes(raw)
                jobs["direct"]["sha256"] = hashlib.sha256(raw).hexdigest()
                self.assertIn("direct", run())
