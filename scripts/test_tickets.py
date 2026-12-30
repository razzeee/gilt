from pathlib import Path
import subprocess
import sys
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

    def cli(self, *args, exit_code=0):
        result = subprocess.run(
            [sys.executable, Path(__file__).with_name("tickets.py"), self.root.parent, *args],
            capture_output=True, text=True)
        self.assertEqual(result.returncode, exit_code, result.stderr)
        return result.stderr if exit_code else result.stdout

    def test_status_distinguishes_blocked_and_finished_work(self):
        self.first.write_text(self.first.read_text().replace("ready-for-agent", "blocked")
                              + "\nWaiting for review.\n")
        self.assertEqual(self.cli("--status"),
                         "0 done, 0 in progress, 1 blocked, 0 ready, 1 waiting\n"
                         "01: Build [blocked]\n02: Run [waiting] (blocked by: 01)\n")
        for ticket, state in [(self.first, "blocked"), (self.second, "ready-for-agent")]:
            ticket.write_text(ticket.read_text().replace(state, "done").replace("[ ]", "[x]"))
        self.assertEqual(self.cli("--status"),
                         "2 done, 0 in progress, 0 blocked, 0 ready, 0 waiting\n")

    def test_status_orders_unfinished_direct_dependencies(self):
        (self.root / "99-test.md").write_text(
            self.second.read_text().replace("02: Run", "99: Test")
            .replace("01: Build", "02: Run; 01: Build").replace("ready-for-agent", "in-progress"))
        (self.root / "100-ship.md").write_text(
            self.second.read_text().replace("02: Run", "100: Ship")
            .replace("01: Build", "99: Test").replace("ready-for-agent", "blocked"))
        self.assertEqual(self.cli("--status"),
                         "0 done, 1 in progress, 1 blocked, 1 ready, 1 waiting\n"
                         "01: Build [ready]\n02: Run [waiting] (blocked by: 01)\n"
                         "99: Test [in-progress] (blocked by: 01, 02)\n"
                         "100: Ship [blocked] (blocked by: 99)\n")
        self.first.write_text(self.first.read_text().replace("ready-for-agent", "done")
                              .replace("[ ]", "[x]"))
        self.assertEqual(self.cli("--status"),
                         "1 done, 1 in progress, 1 blocked, 1 ready, 0 waiting\n"
                         "02: Run [ready]\n99: Test [in-progress] (blocked by: 02)\n"
                         "100: Ship [blocked] (blocked by: 99)\n")

    def test_status_shows_recorded_reasons(self):
        self.first.write_text(self.first.read_text().replace("ready-for-agent", "in-progress")
                              + "**Reason:** Testing the build.\n")
        self.second.write_text(self.second.read_text().replace("ready-for-agent", "blocked")
                               + "**Reason:** Missing host.\n")
        self.assertEqual(self.cli("--status"),
                         "0 done, 1 in progress, 1 blocked, 0 ready, 0 waiting\n"
                         "01: Build [in-progress]\n  Reason: Testing the build.\n"
                         "02: Run [blocked] (blocked by: 01)\n  Reason: Missing host.\n")

    def test_invalid_reason(self):
        original = self.first.read_text()
        reason = "**Reason:** Missing host.\n"
        for state, fields in [("blocked", "**Reason:**\n"), ("blocked", "**Reason:**   \n"),
                              ("in-progress", reason * 2), ("blocked", "**Reason:**\n" + reason),
                              ("ready-for-agent", reason), ("done", reason)]:
            with self.subTest(state=state, fields=fields):
                self.first.write_text(original.replace("ready-for-agent", state)
                                      .replace("[ ]", "[x]") + fields)
                self.assertRegex(self.cli("--status", exit_code=2), "01-build.md: .*Reason")

    def test_cli_modes(self):
        self.assertEqual(self.cli(), "2 valid tickets, 1 ready\n01: Build\n")
        self.assertEqual(self.cli("--dot"),
                         'digraph tickets {\n  "01" [label="01: Build\\nready-for-agent"];\n'
                         '  "02" [label="02: Run\\nready-for-agent"];\n  "01" -> "02";\n}\n')
        self.cli("--status", "--dot", exit_code=2)
        error = self.cli("--status", "--check-coverage", exit_code=2)
        self.assertIn("no requirements declared", error)
        (self.root.parent / "spec.md").write_text("- [REQ-build] Build\n")
        for ticket in (self.first, self.second):
            ticket.write_text(ticket.read_text() + "**Requirements:** REQ-build\n")
        self.assertEqual(self.cli("--status", "--check-coverage"), self.cli("--status"))
        self.first.write_text(self.first.read_text().replace("None", "03: Missing"))
        self.assertIn("missing or mismatched blocker 03: Missing", self.cli("--status", exit_code=2))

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
