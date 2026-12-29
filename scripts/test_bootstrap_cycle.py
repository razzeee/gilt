import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest


ROOT = Path(__file__).resolve().parents[1]


class BootstrapCycle(unittest.TestCase):
    def test_seed_reports_each_missing_tool_before_staging(self):
        with tempfile.TemporaryDirectory() as work:
            root = Path(work)
            tools = root / "bin"
            tools.mkdir()
            previous = root / "previous"
            previous.write_text("keep")
            for name in "cat cmp cp dirname mkdir mktemp mv rm sed as ld".split():
                (tools / name).symlink_to(shutil.which(name))
            for name in ("gcc", "z3"):
                tool = tools / name
                tool.write_text("#!/bin/sh\nexit 1\n")
                tool.chmod(0o700)
            for tool in list(tools.iterdir()):
                with self.subTest(tool=tool.name):
                    tool.rename(root / "hidden")
                    result = subprocess.run(
                        [ROOT / "bootstrap/gilt", "bootstrap", "stage"], cwd=root,
                        env={"PATH": str(tools)}, capture_output=True, text=True,
                    )
                    (root / "hidden").rename(tool)
                    self.assertEqual(result.returncode, 2, result.stderr)
                    self.assertEqual(result.stderr, f"gilt: C bootstrap: missing {tool.name}\n")
                    self.assertEqual(set(root.iterdir()), {tools, previous})
                    self.assertEqual(previous.read_text(), "keep")

    def test_seed_only_accepts_bootstrap(self):
        with tempfile.TemporaryDirectory() as work:
            root = Path(work)
            seed = root / "gilt"
            shutil.copy(ROOT / "bootstrap/gilt", seed)
            driver = root / "gilt-driver"
            driver.write_text("#!/bin/sh\ntouch called\nexit 42\n")
            driver.chmod(0o700)
            usage = "gilt bootstrap [STAGE] OUTPUT\n"
            for args in [("-h",), ("--help",), ("lsp",), ("prove", "input"),
                         ("rebuild", "out"), ("build", "--list-targets"), ()]:
                with self.subTest(args=args):
                    result = subprocess.run([seed, *args], cwd=root, capture_output=True, text=True)
                    expected = (0, usage, "") if args in [("-h",), ("--help",)] else (2, "", usage)
                    self.assertEqual((result.returncode, result.stdout, result.stderr), expected)
                    self.assertEqual(set(root.iterdir()), {seed, driver})

    def test_seed_does_not_retry_failed_prior_compiler(self):
        with tempfile.TemporaryDirectory() as work:
            root = Path(work)
            prior = root / "previous compiler"
            prior.write_text("""#!/bin/sh
shell=${1%/*}/gilt
if [ -e "$shell" ] || [ -L "$shell" ]; then exit 1; fi
echo previous-failed >&2
exit 42
""")
            prior.chmod(0o700)
            tools = root / "bin"
            tools.mkdir()
            decoy = tools / prior.name
            decoy.write_text("#!/bin/sh\ntouch called\nexit 43\n")
            decoy.chmod(0o700)
            env = dict(os.environ, PATH=f"{tools}:{os.environ['PATH']}", CC="missing-cc")

            def bootstrap(stage):
                return subprocess.run(
                    [ROOT / "bootstrap/gilt", "bootstrap", stage, "out"],
                    cwd=root, capture_output=True, text=True, env=env,
                )

            for stage in (prior, f"./{prior.name}", prior.name):
                with self.subTest(stage=stage):
                    result = bootstrap(stage)
                    self.assertEqual((result.returncode, result.stderr), (42, "previous-failed\n"))
                    self.assertEqual(set(root.iterdir()), {prior, tools})

            prior.unlink()
            missing = bootstrap(prior.name)
            self.assertNotEqual(missing.returncode, 0)
            self.assertIn(prior.name, missing.stderr)
            self.assertEqual(set(root.iterdir()), {tools})

    def test_edit_and_regenerate(self):
        with tempfile.TemporaryDirectory() as work:
            root = Path(work)
            bootstrap = shutil.copytree(ROOT / "bootstrap", root / "bootstrap")
            (root / "src").mkdir()
            shutil.copy(ROOT / "src/runtime.c", root / "src")

            def generate(*args):
                return subprocess.run(
                    [sys.executable, bootstrap / "generate.py", "--from-c-seed", *args],
                    cwd=root, capture_output=True, text=True, timeout=120,
                )

            table = bootstrap / "byte_classes.in"
            original = table.read_bytes()
            table.write_bytes(b"[]\n")
            stale = generate("--check")
            self.assertNotEqual(stale.returncode, 0)
            self.assertIn("bootstrap byte_classes is stale", stale.stderr)
            self.assertEqual(table.read_bytes(), b"[]\n")
            repaired = generate()
            self.assertEqual(repaired.returncode, 0, repaired.stderr)
            self.assertEqual(table.read_bytes(), original)

            source = bootstrap / "compiler.gilt"
            seed = bootstrap / "compiler.in"
            clean = source.read_text()
            reviewed = seed.read_bytes()
            self.assertIn("n <= 65536", clean)
            source.write_text(clean.replace("n <= 65536", "n <= 65537"))
            faulty = generate()
            self.assertNotEqual(faulty.returncode, 0)
            self.assertIn("expected rejection of 'let x[65537];'", faulty.stderr)
            self.assertEqual(seed.read_bytes(), reviewed)

            source.write_text(clean.replace("n <= 65536", "n < 65537"))
            edited = generate()
            self.assertEqual(edited.returncode, 0, edited.stderr)
            self.assertNotEqual(seed.read_bytes(), reviewed)
            source.write_text(clean)
            restored = generate()
            self.assertEqual(restored.returncode, 0, restored.stderr)
            self.assertEqual(seed.read_bytes(), reviewed)
            checked = generate("--check")
            self.assertEqual(checked.returncode, 0, checked.stderr)
