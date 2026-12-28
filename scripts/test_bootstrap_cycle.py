from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest


ROOT = Path(__file__).resolve().parents[1]


class BootstrapCycle(unittest.TestCase):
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
