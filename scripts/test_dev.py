import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest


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
        for name in ("dev", "doctor.py"):
            shutil.copy2(Path(__file__).with_name(name), self.main / "scripts")
        shutil.copytree(Path(__file__).with_name("missing-solver"), self.main / "scripts/missing-solver")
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
