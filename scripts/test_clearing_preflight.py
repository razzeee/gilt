import json
import tempfile
import unittest
from pathlib import Path
from types import SimpleNamespace

from clearing_preflight import check


class Controls(unittest.TestCase):
    def test_partial_run_leaves_frozen_controls_alone(self):
        with tempfile.TemporaryDirectory() as work:
            root = Path(work)
            saved = root / "rust-controls.json"
            saved.write_text("frozen")
            study = SimpleNamespace(
                OUT=root, LANGUAGES=["rust"], FAULTS={"antipode"},
                load=lambda p: json.loads(p.read_text()),
            )

            def run(language):
                (study.OUT / f"{language}-controls.json").write_text("{}")

            study.run = run
            with tempfile.TemporaryDirectory(dir=root) as scratch:
                with self.assertRaisesRegex(RuntimeError, "incomplete controls"):
                    check(study, Path(scratch))
            self.assertEqual(study.OUT, root)
            self.assertEqual(saved.read_text(), "frozen")
            self.assertFalse(Path(scratch).exists())
