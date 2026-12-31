import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch


class Dev(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name).resolve()
        self.main = self.root / "project"
        self.linked = self.root / "elsewhere" / "linked tree"
        self.config = self.root / "gilt/dev.sh"
        self.config.parent.mkdir()
        self.config.write_text('export CARGO_TARGET_DIR="$XDG_CONFIG_HOME/build"\n')
        (self.main / "scripts").mkdir(parents=True)
        for name in ("dev", "doctor.py", "missing-z3.sh"):
            shutil.copy2(Path(__file__).with_name(name), self.main / "scripts")
        self.env = dict(PATH=os.environ["PATH"], HOME=str(self.root),
                        XDG_CONFIG_HOME=str(self.root))

        def git(*args):
            subprocess.run(["git", "-c", "user.name=Test", "-c", "user.email=t@example.org",
                            *args], cwd=self.main, env=self.env, check=True, capture_output=True)

        git("init")
        git("add", "scripts")
        git("commit", "-m", "fixture")
        git("worktree", "add", "--detach", self.linked)

    def standalone(self):
        tools = self.root / "tools"
        tools.mkdir()
        for name in "bash sh python3 dirname mktemp mkdir rm cp cat sed cmp mv gcc as ld".split():
            (tools / name).symlink_to(shutil.which(name))
        (tools / "z3").symlink_to(shutil.which(os.environ.get("GILT_Z3", "z3")))
        self.env.update(PATH=str(tools), LD_LIBRARY_PATH=os.environ.get("LD_LIBRARY_PATH", ""))
        return tools

    def executable(self, path, body):
        path.write_text("#!/bin/sh\n" + body + "\n")
        path.chmod(0o755)
        return path

    def install_tools(self):
        self.env["PATH"] = f"{self.root}:{self.env['PATH']}"
        for name in ("clang", "wasm-ld"):
            self.executable(self.root / name, 'for arg do out=$arg; done\nprintf "\\000asm" > "$out"')
        self.executable(self.root / "node", "exit 0")
        self.executable(self.root / "z3", "echo sat")

    def test_solver_override_in_both_checkouts(self):
        self.install_tools()
        self.executable(self.root / "z3", "exit 42")
        solver = self.executable(self.config.parent / "chosen solver",
                                 'if [ "$1" = -in ]; then echo sat; else echo "$LD_LIBRARY_PATH"; fi')
        self.config.write_text('export GILT_Z3="$HOME/gilt/chosen solver" LD_LIBRARY_PATH="$HOME/lib"\n')
        for tree in (self.main, self.linked):
            report = self.dev(tree, "doctor", "test")
            self.assertIn(f"z3: {solver}", report.stdout)
            child = self.dev(tree, "sh", "-c", '"$GILT_Z3" && z3', check=False)
            self.assertEqual(child.returncode, 0, child)
            self.assertEqual(child.stdout, f"{self.root}/lib\n" * 2)

    def test_broken_override(self):
        self.install_tools()
        self.env["GILT_Z3"] = str(self.root / "broken")
        for body in (None, "exit 4", "exit 0", "echo unknown"):
            if body:
                self.executable(self.root / "broken", body)
            report = self.dev(self.main, "doctor", "test", check=False)
            self.assertNotEqual(report.returncode, 0)
            self.assertIn("set GILT_Z3", report.stdout + report.stderr)

    def test_missing_override_only_blocks_solver_use(self):
        self.install_tools()
        self.env["GILT_Z3"] = str(self.root / "missing")
        self.dev(self.main, "python3", "-c", "pass")
        child = self.dev(self.main, "sh", "-c", "z3 -in", check=False)
        self.assertNotEqual(child.returncode, 0)
        self.assertIn("GILT_Z3", child.stderr)

    def test_tool_failures(self):
        for name, message, remedy in (
            ("clang", "libLLVM.so: cannot open shared object file", "LD_LIBRARY_PATH"),
            ("clang", "no available targets", "wasm32"),
            ("wasm-ld", "link failed", "install wasm-ld"),
            ("node", "cannot start", "install Node.js"),
            ("gcc", "missing libgcc", "install GCC"),
            ("git", "git failed", "install Git"),
            ("gh", "gh failed", "install GitHub CLI"),
            ("ssh-keygen", "ssh failed", "install OpenSSH"),
        ):
            with self.subTest(name=name, message=message):
                self.install_tools()
                self.executable(self.root / name, f"echo '{message}' >&2; exit 1")
                report = self.dev(self.main, "doctor", "test", check=False)
                self.assertNotEqual(report.returncode, 0)
                self.assertRegex(report.stdout, rf"{name} -.*: {message}")
                self.assertIn(remedy, report.stdout)

    def test_bootstrap_without_release_tools(self):
        self.standalone()
        self.install_tools()
        self.dev(self.main, "doctor", "bootstrap")
        result = self.dev(self.main, "doctor", "test", check=False)
        self.assertNotEqual(result.returncode, 0)
        for name in ("git", "gh", "ssh-keygen"):
            self.assertIn(f"{name}: missing", result.stdout)

    def test_optional_wasm_target(self):
        self.install_tools()
        for name in ("cargo", "rustc", "gcc"):
            self.executable(self.root / name, "exit 0")
        self.executable(self.root / "clang", "echo 'no available targets' >&2; exit 1")
        for profile in ("seed", "reference"):
            result = self.dev(self.main, "doctor", profile)
            self.assertIn("Standalone Wasm tools: missing", result.stdout)
            self.assertIn("clang --target=wasm32", result.stdout)

    def test_standalone_doctor(self):
        tools = self.standalone()
        for args in ((), ("doctor",)):
            result = self.dev(self.main, *args, check=False)
            self.assertEqual(result.returncode, 0, result)
            self.assertIn("z3:", result.stdout)
        reference = self.dev(self.main, "doctor", "reference", check=False)
        self.assertNotEqual(reference.returncode, 0)
        self.assertIn("cargo: missing", reference.stdout)
        (tools / "z3").unlink()
        missing = self.dev(self.main, check=False)
        self.assertNotEqual(missing.returncode, 0)
        self.assertIn("z3: missing", missing.stdout)

    def seed_checkout(self):
        tools = self.standalone()
        root = Path(__file__).resolve().parents[1]
        shutil.copytree(root / "bootstrap", self.main / "bootstrap")
        (self.main / "src").symlink_to(root / "src")
        shutil.copy2(root / "scripts/smoke.py", self.main / "scripts")
        return tools

    def test_seed_failures(self):
        tools = self.seed_checkout()
        seed = self.main / "bootstrap/compiler.in"
        original = seed.read_bytes()
        seed.write_text("#error broken seed\n")
        failed = self.dev(self.main, "smoke", check=False)
        self.assertNotEqual(failed.returncode, 0)
        self.assertIn("broken seed", failed.stderr)
        seed.write_bytes(original)
        (tools / "z3").unlink()
        for command in ("build", "smoke"):
            failed = self.dev(self.main, command, check=False)
            self.assertNotEqual(failed.returncode, 0)
            self.assertIn("missing z3", failed.stderr)
            self.assertNotIn("verified", failed.stdout)

    def test_seed_smoke(self):
        self.seed_checkout()
        result = self.dev(self.main, "smoke", check=False, timeout=180)
        self.assertEqual(result.returncode, 0, result)
        self.assertIn("verified", result.stdout)
        self.assertIn("counterexample: n=255", result.stdout)

    def test_bootstrap_suite_and_comparison_commands(self):
        self.standalone()
        (self.main / "scripts/check-bootstrap.sh").write_text('pwd\nexit 3\n')
        result = self.dev(self.main, "test", check=False)
        self.assertEqual(result.returncode, 3, result)
        self.assertEqual(result.stdout.strip(), str(self.main))
        split = self.root / "language-benchmarks"
        split.mkdir()
        (split / "smoke.py").write_text("import sys\nprint(*sys.argv[1:])\n")
        result = self.dev(self.main, "compare", "--rounds", "3")
        self.assertEqual(result.stdout, "--rounds 3\n")

    def dev(self, tree, *args, check=True, timeout=10):
        return subprocess.run([tree / "scripts/dev", *args], cwd=self.root, env=self.env,
                              text=True, capture_output=True, check=check, timeout=timeout)

    def suite_fixture(self, tree, cases):
        for name in ("suite.py", "full_suite.py"):
            shutil.copy2(Path(__file__).with_name(name), tree / "scripts")
        with (tree / "scripts/full_suite.py").open("a") as policy:
            policy.write('\nREQUIRED = {"test_sample"}\n')
            policy.write('REVISION_INDEPENDENT = {"test_sample.Sample.test_once"}\n')
        (tree / "scripts/test_sample.py").write_text(
            "import unittest\nclass Sample(unittest.TestCase):\n" + cases)
        return Path(self.dev(tree, "printenv", "CARGO_TARGET_DIR").stdout.strip()) / "verification"

    def clean_fixture(self, tree, cases):
        for name in ("rustc", "cargo"):
            self.executable(self.root / name, "exit 0")
        output = self.suite_fixture(tree, cases)
        (tree / ".gitignore").write_text("__pycache__/\nevidence/\n")

        def git(*args):
            subprocess.run(["git", "-c", "user.name=Test", "-c", "user.email=t@example.org",
                            *args], cwd=tree, env=self.env, check=True, capture_output=True)

        git("add", ".")
        git("commit", "-m", "Discovery tests")
        return output, git

    def clean_run(self, tree, cases="    def test_ok(self): pass\n"):
        output, git = self.clean_fixture(tree, cases)
        self.dev(tree, "suite", "full")
        path, = output.glob("*/summary.json")
        return path, git

    def test_reuse_full_after_merge(self):
        self.install_tools()
        for tree in (self.main, self.linked):
            path, git = self.clean_run(tree, """
    def test_once(self):
        from pathlib import Path
        (Path.home() / 'ran').touch(exist_ok=False)
""")
            git("branch", tree.name.replace(" ", "-") + "-side")
            git("commit", "--allow-empty", "-m", "History only")
            git("checkout", tree.name.replace(" ", "-") + "-side")
            git("merge", "--no-ff", "-", "-m", "Merge")
            result = self.dev(tree, "suite", "full", "--reuse", path, check=False)
            self.assertEqual(result.returncode, 0, result)
            self.assertIn("reuse", result.stdout)
            self.assertEqual(list(path.parents[1].glob("*/summary.json")), [path])
            (self.root / "ran").unlink()

    def test_retirement_requires_exact_full_revision_and_compiler(self):
        with patch.object(sys, "path", [str(Path(__file__).parent), *sys.path]):
            from retirement_inventory import ADDITIONAL_CHECKS

        self.install_tools()
        for path in Path(__file__).parent.glob("*.py"):
            if not path.name.startswith("test_"):
                shutil.copy2(path, self.main / "scripts")
        compiler = self.executable(self.root / "compiler", "exit 0")
        self.env["GILT_REFERENCE"] = str(compiler)
        (self.main / "scripts/test_self_host.py").write_text(
            "import unittest\nclass SelfHost(unittest.TestCase):\n"
            + "".join(f"    def {case}(self): pass\n"
                      for case in ADDITIONAL_CHECKS["scripts/test_self_host.py"]))
        path, git = self.clean_run(self.main, "    def test_once(self): pass\n")

        def discovery():
            run = self.dev(self.main, "suite", "retirement", "--full-summary", path, check=False)
            self.assertEqual(run.returncode, 1, run)
            results = json.loads(run.stdout)["requirements"]
            self.assertEqual(results["freeze"]["status"], "incomplete")
            self.assertEqual(results["reference"]["status"], "missing")
            return results["full"]

        self.assertEqual(discovery()["status"], "passed")
        git("commit", "--allow-empty", "-m", "Same tree")
        self.assertIn("revision", discovery()["reason"])
        self.executable(compiler, "exit 1")
        stale = discovery()
        self.assertEqual(stale["status"], "stale")
        self.assertIn("revision", stale["reason"])
        self.assertIn("inputs.reference", stale["reason"])

    def test_full_reuse_requires_reviewed_revision_independence(self):
        self.install_tools()
        (self.main / "scripts/test_release_inventory.py").write_text("""
import subprocess, unittest
class Inventory(unittest.TestCase):
    def test_revision(self):
        self.assertTrue(subprocess.check_output(["git", "rev-parse", "HEAD"]))
""")
        path, git = self.clean_run(self.main)
        git("commit", "--allow-empty", "-m", "New revision")
        self.reject_reuse(path, "revision")

    def test_comparison_does_not_import_discovered_tests(self):
        self.install_tools()
        path, _ = self.clean_run(self.main, """
    from pathlib import Path
    (Path.home() / "imported").touch()
    def test_ok(self): pass
""")
        marker = self.root / "imported"
        marker.unlink()
        self.dev(self.main, "suite", "full", "--reuse", path)
        self.assertFalse(marker.exists())
        (self.main / ".git/info/exclude").write_text("scripts/test_extra.py\n")
        (self.main / "scripts/test_extra.py").touch()
        self.reject_reuse(path, "selection")

    def reject_reuse(self, path, *reasons):
        run = self.dev(self.main, "suite", "full", "--reuse", path, check=False)
        self.assertEqual(run.returncode, 1, run)
        for reason in reasons:
            self.assertIn(reason, run.stderr)
        self.assertNotIn("Traceback", run.stderr)

    def test_reuse_requires_original_complete_local_record(self):
        self.install_tools()
        path, _ = self.clean_run(self.main)
        original = path.read_bytes()
        report = json.loads(original)
        for key, value in (("coverage", "failed"), ("tests", "failed"), ("capture", "incomplete"),
                           ("unexpected_skips", ["test_sample.Sample.test_ok"]),
                           ("profile", "standalone"), ("selection", []), ("tools", {}),
                           ("version", True), ("revision", None), ("failures", ["failed"]),
                           ("counts", dict(report["counts"], run=0))):
            with self.subTest(key=key):
                path.write_text(json.dumps({**report, key: value}))
                self.reject_reuse(path, key)
        for raw in (b"{", b"[]", b"null", original + b" "):
            path.write_bytes(raw)
            self.reject_reuse(path)
        path.write_bytes(original)
        self.reject_reuse(shutil.copy(path, self.root), "worktree")
        path.with_name("tests.log").write_bytes(b"")
        self.reject_reuse(path, "log")

    def test_reuse_checks_inputs_and_tree(self):
        self.install_tools()
        engine = self.executable(self.root / "engine", "exit 0")
        cc = self.executable(self.root / "custom cc", "exit 0")
        self.env.update(APPLICATION_ENGINE=str(engine), CC=str(cc))
        evidence = self.main / "evidence/assurance-routing-v1"
        evidence.mkdir(parents=True)
        (evidence / "progress.json").write_text("{}")
        (evidence / "public.json").write_text("[]")
        compiler = self.executable(self.root / "compiler", "exit 0")
        self.env["GILT_REFERENCE"] = str(compiler)
        path, git = self.clean_run(self.main)
        self.dev(self.main, "suite", "full", "--reuse", path)
        self.env["APPLICATION_ENGINE"] = str(cc)
        self.reject_reuse(path, "environment")
        self.env["APPLICATION_ENGINE"] = str(engine)
        for item, reason in ((self.root / "z3", "z3"), (compiler, "reference"),
                             (engine, "APPLICATION_ENGINE"), (cc, "CC"),
                             (evidence / "public.json", "benchmark"),
                             (self.main / "scripts/suite.py", "runner"),
                             (self.main / "scripts/dev", "policy")):
            with self.subTest(item=item):
                original = item.read_bytes()
                item.write_bytes(original + b"\n")
                self.reject_reuse(path, reason)
                item.write_bytes(original)
        self.env["GILT_REQUIRE_WASM"] = "1"
        (self.main / "new").touch()
        self.reject_reuse(path, "environment", "dirty")
        del self.env["GILT_REQUIRE_WASM"]
        git("add", "new")
        git("commit", "-m", "New tree")
        self.reject_reuse(path, "tree")

    def test_reuse_rejects_hidden_changes_and_unidentified_builds(self):
        self.install_tools()
        self.env["GILT_TEST_REPRODUCE"] = str(self.root / "missing")
        path, git = self.clean_run(self.main)
        self.reject_reuse(path, "GILT_TEST_REPRODUCE")
        git("update-index", "--assume-unchanged", ".gitignore")
        (self.main / ".gitignore").write_text("__pycache__/\n")
        self.reject_reuse(path, "index")

    def test_reuse_rejects_unknown_and_unstable_inputs(self):
        self.install_tools()
        self.env["GILT_REFERENCE"] = str(self.root / "missing")
        path, _ = self.clean_run(self.main, """
    def test_change(self):
        from pathlib import Path
        (Path.home() / "node").write_text("changed")
""")
        self.reject_reuse(path, "reference", "node")
        self.executable(self.root / "node", "exit 0")
        self.reject_reuse(path, "reference", "during")

    def test_full_discovery(self):
        for tree in (self.main, self.linked):
            output = self.suite_fixture(tree, """
    def test_ok(self): pass
    def test_fail(self): self.fail("private failure details")
    def test_error(self): raise ValueError()
    def test_skip(self): self.skipTest("missing fixture")
""")
            direct = self.dev(tree, "sh", "-c",
                              'cd "$GILT_ROOT" && python3 -m unittest discover -s scripts '
                              "-p 'test_*.py' -v", check=False)
            run = self.dev(tree, "suite", "full", check=False)
            self.assertEqual(run.returncode, 1, run)
            path, = output.glob("*/summary.json")
            log = path.with_name("tests.log")
            for file in (path.parent, path, log):
                self.assertEqual(file.stat().st_mode & 0o077, 0)
            self.assertEqual(log.read_text().split("\n\n")[0], direct.stderr.split("\n\n")[0])
            self.assertNotIn("private failure details", path.read_text() + run.stdout)
            report = json.loads(path.read_text())
            self.assertEqual(report["counts"]["run"], 4)
            self.assertEqual(report["failures"], ["test_sample.Sample.test_fail"])
            self.assertEqual(report["errors"], ["test_sample.Sample.test_error"])
            self.assertEqual(report["skips"], [{"id": "test_sample.Sample.test_skip",
                                                 "reason": "missing fixture"}])
            self.assertEqual(report["tests"], "failed")
            self.assertEqual(report["coverage"], "failed")
            self.assertEqual(report["capture"], "complete")

    def test_log_quota(self):
        for tree, outcome in ((self.main, "passed"), (self.linked, "failed")):
            output = self.suite_fixture(tree, f"""
    def test_a(self): pass
    def test_b(self):
        import resource, signal
        signal.signal(signal.SIGXFSZ, signal.SIG_IGN)
        resource.setrlimit(resource.RLIMIT_FSIZE, (1, resource.RLIM_INFINITY))
        if '{outcome}' == 'failed': self.fail()
    def test_c(self):
        import resource
        resource.setrlimit(resource.RLIMIT_FSIZE, (resource.RLIM_INFINITY,)*2)
    def test_d(self): pass
""")
            run = self.dev(tree, "suite", "full", check=False)
            self.assertIn("tests.log", run.stderr)
            path, = output.glob("*/summary.json")
            report = json.loads(path.read_text())
            self.assertEqual(report["tests"], outcome)
            self.assertEqual(report["counts"]["run"], 4)
            self.assertEqual(report["capture"], "incomplete")
            self.assertTrue(report["capture_errors"])
            self.assertEqual(run.returncode, 1 if outcome == "failed" else 2)

    def test_incomplete_suite(self):
        output = self.suite_fixture(self.main, """
    def test_interrupt(self): raise KeyboardInterrupt
""")
        run = self.dev(self.main, "suite", "full", check=False)
        self.assertEqual(run.returncode, 130)
        self.assertIn("capture=incomplete", run.stderr)
        self.assertFalse(list(output.glob("*/summary.json")))
        output = self.suite_fixture(self.linked, """
    def test_limit(self):
        import resource, signal
        signal.signal(signal.SIGXFSZ, signal.SIG_IGN)
        resource.setrlimit(resource.RLIMIT_FSIZE, (1, 1))
        self.fail()
""")
        run = self.dev(self.linked, "suite", "full", check=False)
        self.assertEqual(run.returncode, 3, run)
        self.assertIn("tests=failed", run.stdout)
        self.assertIn("summary.json", run.stderr)
        self.assertIn("capture=incomplete", run.stdout)
        self.assertFalse(list(output.glob("*/summary.json")))

    def test_receipt_write_failure(self):
        self.install_tools()
        output, _ = self.clean_fixture(self.main, """
    def test_ok(self):
        from pathlib import Path
        replace = Path.replace
        def publish(source, destination):
            if destination.suffix == ".complete":
                raise OSError(122, "Disk quota exceeded")
            return replace(source, destination)
        Path.replace = publish
""")
        run = self.dev(self.main, "suite", "full", check=False)
        self.assertEqual(run.returncode, 3, run)
        self.assertIn("tests=passed coverage=passed capture=incomplete", run.stdout)
        self.assertIn(".complete: Disk quota exceeded", run.stderr)
        self.assertNotIn("summary.json:", run.stderr)
        path, = output.glob("*/summary.json")
        report = json.loads(path.read_text())
        self.assertEqual(report["capture"], "incomplete")
        self.assertIn(".complete: Disk quota exceeded", report["capture_errors"][0])
        self.reject_reuse(path, "capture", "completion")

    def test_suite_preflight(self):
        output = self.suite_fixture(self.main, """
    def test_start(self):
        import pathlib
        pathlib.Path("started").touch()
""")
        output.touch()
        run = self.dev(self.main, "suite", "full", check=False)
        self.assertEqual(run.returncode, 3)
        self.assertIn("capture=incomplete", run.stderr)
        output.unlink()
        with self.config.open("a") as config:
            config.write("gilt_preflight() { return 49; }\n")
        self.assertEqual(self.dev(self.main, "suite", "full", check=False).returncode, 49)
        self.assertFalse(output.exists())
        self.assertFalse((self.main / "started").exists())

    def test_suite_needs_python_311(self):
        output = self.suite_fixture(self.main, "    def test_ok(self): pass\n")
        (self.root / "sitecustomize.py").write_text("import sys\nsys.version_info = (3, 10, 0)\n")
        self.env["PYTHONPATH"] = str(self.root)
        run = self.dev(self.main, "suite", "full", check=False)
        self.assertEqual(run.returncode, 2, run)
        self.assertIn("Python 3.11", run.stderr)
        self.assertNotIn("Traceback", run.stderr)
        self.assertFalse(output.exists())

    def test_concurrent_suite_records(self):
        output = self.suite_fixture(self.linked, """
    def test_pass(self): pass
""")
        self.env["GILT_TRIAL_SOURCE"] = "private-input"
        with subprocess.Popen([self.linked / "scripts/dev", "suite", "full"],
                              env=self.env, stdout=subprocess.PIPE) as first:
            second = self.dev(self.linked, "suite", "full")
            stdout, _ = first.communicate(timeout=10)
            self.assertEqual(first.returncode, 0)
        paths = list(output.glob("*/summary.json"))
        self.assertEqual(len(paths), 2)
        for path in paths:
            self.assertIn(str(path.parent), stdout.decode() + second.stdout)
            self.assertNotIn("private-input", path.read_text())
            report = json.loads(path.read_text())
            self.assertEqual(report["version"], 1)
            self.assertEqual(report["profile"], "full")
            self.assertEqual(report["selection"], ["test_sample.Sample.test_pass"])
            for name in ("revision", "tree", "changes", "tools", "inputs", "duration_seconds"):
                self.assertTrue(report[name], name)

    def test_suite_skip_policy(self):
        with patch.object(sys, "path", [str(Path(__file__).parent), *sys.path]):
            import full_suite
            import test_trial_source

        reason = "requires a private trial"
        with patch.dict(os.environ):
            os.environ.pop("GILT_TRIAL_ARCHIVE", None)
            for case in unittest.defaultTestLoader.loadTestsFromTestCase(test_trial_source.MatchingSource):
                with self.subTest(case=case.id()):
                    self.assertTrue(full_suite.optional(case.id(), reason))
                    self.assertFalse(full_suite.optional(case.id(), "different reason"))
                    with patch.dict(os.environ, GILT_TRIAL_ARCHIVE="private-input"):
                        self.assertFalse(full_suite.optional(case.id(), reason))
            self.assertFalse(full_suite.optional("test_trial_source.MatchingSource.test_unknown", reason))

        output = self.suite_fixture(self.main, """
    def test_driver_previous_compiler(self):
        import os
        self.skipTest(os.getenv("GILT_PREVIOUS_COMPILER", "requires a previous installation"))
""")
        host = (self.main / "scripts/test_sample.py").rename(self.main / "scripts/test_self_host.py")
        with (self.main / "scripts/full_suite.py").open("a") as policy:
            policy.write('\nREQUIRED = {"test_self_host"}\n')
        host.write_text(host.read_text().replace("class Sample", "class SelfHost"))
        run = self.dev(self.main, "suite", "full", check=False)
        self.assertEqual(run.returncode, 0, run)
        self.assertIn("skipped=1", run.stdout)
        self.assertIn("test_*.py", run.stdout)
        self.assertIn("Python 3.11", run.stdout)
        self.assertIn("test_self_host.SelfHost.test_driver_previous_compiler: requires a previous installation",
                      run.stdout)
        path, = output.glob("*/summary.json")
        self.assertEqual(json.loads(path.read_text())["coverage"], "passed")
        self.env["GILT_PREVIOUS_COMPILER"] = "private-compiler"
        run = self.dev(self.main, "suite", "full", check=False)
        self.assertEqual(run.returncode, 1)
        self.assertIn("coverage=failed", run.stdout)
        for report in output.glob("*/summary.json"):
            self.assertNotIn("private-compiler", report.read_text())
        del self.env["GILT_PREVIOUS_COMPILER"]
        host.write_text(host.read_text().replace("test_driver_previous_compiler", "test_fixed_point_and_runtime"))
        run = self.dev(self.main, "suite", "full", check=False)
        self.assertEqual(run.returncode, 1, run)
        self.assertIn("unexpected_skips: test_self_host.SelfHost.test_fixed_point_and_runtime", run.stdout)
        host.unlink()
        run = self.dev(self.main, "suite", "full", check=False)
        self.assertEqual(run.returncode, 1)
        self.assertIn("run=0", run.stdout)

    def test_missing_full_group(self):
        output = self.suite_fixture(self.main, "    def test_ok(self): pass\n")
        with (self.main / "scripts/full_suite.py").open("a") as policy:
            policy.write('\nREQUIRED.add("test_release_inventory")\n')
        run = self.dev(self.main, "suite", "full", check=False)
        self.assertEqual(run.returncode, 1, run)
        self.assertIn("missing required group: test_release_inventory", run.stdout)
        path, = output.glob("*/summary.json")
        self.assertEqual(json.loads(path.read_text())["missing_groups"], ["test_release_inventory"])

    def test_reference_skip_requires_a_missing_dependency(self):
        self.install_tools()
        self.env["GILT_TRANSLATION_CHECKER"] = str(self.root / "z3")
        self.suite_fixture(self.main, "    def test_ok(self): pass\n")
        (self.main / "scripts/test_self_host.py").write_text("""
import unittest
class SelfHost(unittest.TestCase):
    def test_driver_project_translation(self):
        self.skipTest("build the reference with cargo build --locked --bin gilt")
    def test_project_integer_conversion_hint(self):
        with self.subTest(source="example"):
            self.skipTest("build the reference with cargo build --locked --bin gilt")
""")
        run = self.dev(self.main, "suite", "full", check=False)
        self.assertEqual(run.returncode, 1, run)
        self.assertIn("unexpected_skips: test_self_host.SelfHost.test_driver_project_translation", run.stdout)
        self.assertNotIn("unexpected_skips: test_self_host.SelfHost.test_project_integer_conversion_hint", run.stdout)

    def test_same_commit_in_two_checkouts(self):
        def settings(tree):
            return dict(row.split("=", 1) for row in self.dev(tree, "env").stdout.splitlines())

        main = settings(self.main)
        self.assertEqual(main["CARGO_TARGET_DIR"], str(self.root / "build"))
        linked = settings(self.linked)
        target = linked["CARGO_TARGET_DIR"]
        self.assertNotEqual(target, main["CARGO_TARGET_DIR"])
        self.assertEqual(settings(self.linked)["CARGO_TARGET_DIR"], target)
        self.assertEqual(linked["CARGO_BUILD_BUILD_DIR"], target)
        self.assertEqual(linked["PATH"].split(os.pathsep)[0], target + "/release")
        self.assertTrue(Path(linked["TMPDIR"]).is_dir())
        self.assertNotEqual(linked["TMPDIR"], main["TMPDIR"])
        self.assertEqual(linked["GILT_ROOT"], str(self.linked))
        self.assertEqual(linked["SPLIT_ROOT"], str(self.root / "language-benchmarks"))

    def test_explicit_temp_and_unusable_build_directory(self):
        tmp = self.root / "shared tmp"
        self.env["TMPDIR"] = str(tmp)
        self.install_tools()
        report = self.dev(self.linked, "doctor")
        self.assertIn(f"Temporary: {tmp}, writable", report.stdout)
        self.assertIn(f"Build: {self.root}/build/worktrees/", report.stdout)
        self.assertEqual(self.dev(self.linked, "sh", "-c", "echo $TMPDIR").stdout.strip(), str(tmp))
        bad = self.root / "file"
        bad.touch()
        for key in ("TMPDIR", "CARGO_TARGET_DIR"):
            with self.subTest(key=key):
                self.config.write_text(f'export {key}="$HOME/file/subdir"\n')
                failed = self.assert_command_stopped()
                self.assertIn(str(bad / "subdir"), failed.stderr)

    def assert_command_stopped(self):
        result = self.dev(self.main, "python3", "-c", "open('ran','w')", check=False)
        self.assertNotEqual(result.returncode, 0)
        self.assertFalse((self.root / "ran").exists())
        return result

    def test_preflight_stops_command(self):
        for body, status in (("return 7", 7), ("false", 1), ("false; true", 1)):
            with self.subTest(body=body):
                self.config.write_text(f"gilt_preflight() {{ {body}; }}\n")
                result = self.assert_command_stopped()
                self.assertEqual(result.returncode, status)
                self.assertIn(f"gilt_preflight failed for python3 (exit {status})", result.stderr)

    @unittest.skipUnless(shutil.which("flock"), "requires flock")
    def test_command_holds_shared_lock(self):
        self.config.write_text('GILT_BUILD_LOCK="$XDG_CONFIG_HOME/lock"\n')
        lock = self.root / "lock"
        result = self.dev(self.linked, "flock", "-n", lock, "true", check=False)
        self.assertEqual(result.returncode, 1)
        subprocess.run(["flock", "-n", lock, "true"], check=True)
