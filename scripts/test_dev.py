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
        shutil.copy2(Path(__file__).with_name("dev"), self.main / "scripts/dev")
        self.env = dict(PATH=os.environ["PATH"], HOME=str(self.root),
                        XDG_CONFIG_HOME=str(self.root))

        def git(*args):
            subprocess.run(["git", "-c", "user.name=Test", "-c", "user.email=t@example.org",
                            *args], cwd=self.main, env=self.env, check=True, capture_output=True)

        git("init")
        git("add", "scripts/dev")
        git("commit", "-m", "fixture")
        git("worktree", "add", "--detach", self.linked)

    def dev(self, tree, *args, check=True):
        return subprocess.run([tree / "scripts/dev", *args], cwd=self.root, env=self.env,
                              text=True, capture_output=True, check=check, timeout=10)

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
