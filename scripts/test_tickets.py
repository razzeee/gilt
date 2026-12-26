from pathlib import Path
import tempfile
import unittest

from scripts.tickets import load, ready


class Tickets(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name) / "issues"
        self.root.mkdir()
        self.first = self.root / "01-build.md"
        self.first.write_text("# 01: Build\n**What to build:** A program\n**Blocked by:** None\n"
                              "**Status:** ready-for-agent\n- [ ] Runs\n")
        self.second = self.root / "02-run.md"
        self.second.write_text(self.first.read_text().replace("01: Build", "02: Run")
                               .replace("None", "01: Build"))

    def test_available_work(self):
        self.assertEqual(list(ready(load(self.root))), ["01: Build"])
        self.first.write_text(self.first.read_text().replace("ready-for-agent", "done")
                              .replace("[ ]", "[x]"))
        self.assertEqual(list(ready(load(self.root))), ["02: Run"])

    def test_done_requires_every_item(self):
        self.first.write_text(self.first.read_text().replace("ready-for-agent", "done")
                              + "- [x] Compiles\n")
        with self.assertRaisesRegex(ValueError, "unchecked"):
            load(self.root)

    def test_coverage(self):
        spec = self.root.parent / "spec.md"
        spec.write_text("- [REQ-build] Build\n- [REQ-run] Run\n")
        self.first.write_text(self.first.read_text() + "**Requirements:** REQ-build\n")
        original = self.second.read_text()
        for value, error in [("", "Requirements"), ("REQ-typo", "unknown"),
                             ("REQ-build", "uncovered.*REQ-run")]:
            with self.subTest(value=value), self.assertRaisesRegex(ValueError, error):
                self.second.write_text(original + f"**Requirements:** {value}\n")
                load(self.root)
        self.second.write_text(original + "**Requirements:** REQ-build, REQ-run\n")
        self.assertEqual(list(ready(load(self.root))), ["01: Build"])
        for text, error in [("No IDs", "no requirements"), ("[REQ-a] A\n[REQ-a] B", "duplicate")]:
            spec.write_text(text)
            with self.assertRaisesRegex(ValueError, error):
                load(self.root, check_coverage=True)
        spec.unlink()
        with self.assertRaisesRegex(ValueError, "spec.md"):
            load(self.root)

    def test_invalid_graph(self):
        original = self.first.read_text()
        for before, after in (("None", "02: Run"), ("None", "03: Missing"),
                              ("ready-for-agent", "typo"), ("- [ ] Runs", "")):
            self.first.write_text(original.replace(before, after))
            with self.assertRaises(ValueError):
                load(self.root)
        self.first.write_text(original)
        (self.root / "01-copy.md").write_text(original)
        with self.assertRaisesRegex(ValueError, "duplicate"):
            load(self.root)
