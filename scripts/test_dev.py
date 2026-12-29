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
        self.env = dict(PATH=os.environ["PATH"], HOME=str(self.root),
                        XDG_CONFIG_HOME=str(self.root))

        def git(*args):
            subprocess.run(["git", "-c", "user.name=Test", "-c", "user.email=t@example.org",
                            *args], cwd=self.main, env=self.env, check=True, capture_output=True)

        git("init")
        git("add", "scripts/dev")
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

    def test_preflight_stops_command(self):
        self.config.write_text('gilt_preflight() { return 7; }\n')
        result = self.dev(self.main, "touch", "ran", check=False)
        self.assertEqual(result.returncode, 7)
        self.assertFalse((self.root / "ran").exists())

    @unittest.skipUnless(shutil.which("flock"), "requires flock")
    def test_command_holds_shared_lock(self):
        self.config.write_text('GILT_BUILD_LOCK="$XDG_CONFIG_HOME/lock"\n')
        lock = self.root / "lock"
        result = self.dev(self.linked, "flock", "-n", lock, "true", check=False)
        self.assertEqual(result.returncode, 1)
        subprocess.run(["flock", "-n", lock, "true"], check=True)
