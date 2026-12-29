import hashlib
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

import compare_installed as comparison


class Coverage(unittest.TestCase):
    def test_selected_streams_and_build_routes_need_their_own_results(self):
        audit = comparison.audit({})
        shell = audit["blocking"]["shell_retirement"]
        promotion = audit["blocking"]["default_promotion"]
        self.assertEqual(shell["production"]["test [PATH] --exact ID --jsonl"], "untested")
        self.assertEqual(shell["standalone"]["build --source FILE --backend direct --json"],
                         "untested")
        self.assertEqual(promotion["production"]["verify [PATH] --modular --json"], "untested")
        self.assertNotIn("verify [PATH] --modular --json", shell["production"])
        self.assertNotIn("standalone", promotion)

    def test_comparison_exit_covers_only_requested_scope(self):
        with tempfile.TemporaryDirectory() as work:
            root = Path(work)
            tool = root / "fixture"
            tool.write_text(f"""#!{sys.executable}
import json, sys
code, result = {comparison.CHECKS!r}[" ".join(sys.argv[1:])]
print(json.dumps(result))
sys.exit(code)
""")
            tool.chmod(0o700)
            digest = hashlib.sha256(tool.read_bytes()).hexdigest()
            for gate in ("", "shell_retirement", "default_promotion"):
                output = root / (gate or "comparison")
                args = [sys.executable, comparison.__file__, tool, tool, "--sha256", digest,
                        "--out", output]
                if gate:
                    args.extend(["--require", gate])
                result = subprocess.run(args, cwd=root, capture_output=True)
                self.assertEqual(result.returncode, int(bool(gate)), result.stderr)
                report = json.loads(output.read_text())
                self.assertEqual(report["inventory"]["production"]["check FILE --json"], "passing")
                self.assertEqual(report["inventory"]["production"]["check FILE"], "untested")

    def test_claimed_pass_without_observations_is_not_evidence(self):
        report = comparison.audit({"check boundary.gilt --json": {"status": "passing"}})
        self.assertIn("check FILE --json", report["blocking"]["default_promotion"]["production"])

    def test_review_covers_each_inventory_entry_in_both_directions(self):
        report = comparison.audit({})
        for group, rows in report["inventory"].items():
            self.assertEqual(set(rows), set(report["follow_up"][group]))
            for task in report["follow_up"][group].values():
                self.assertTrue(report["checks"][task])
            for added in (True, False):
                scope = comparison.inventory()
                if added:
                    scope[group]["unreviewed"] = "untested"
                else:
                    scope[group].pop(next(iter(rows)))
                with patch.object(comparison, "inventory", return_value=scope):
                    with self.assertRaisesRegex(ValueError, group):
                        comparison.audit({})

    def test_passing_json_checks_leave_other_formats_and_workflows_open(self):
        cases = {}
        for command, (code, expected) in comparison.CHECKS.items():
            result = {"exit": code, "stdout": json.dumps(expected), "stderr": "",
                      "argv": ["gilt", *command.split()]}
            cases[command] = {"production": result, "installed": result}
        audit = comparison.audit(cases)
        self.assertEqual(audit["blocking"]["default_promotion"]["production"]
                         ["check FILE"], "untested")
        self.assertNotIn("check FILE --json", audit["blocking"]["default_promotion"]["production"])
        self.assertIn("check [PATH] --jsonl", audit["blocking"]["shell_retirement"]["production"])
        self.assertIn("rebuild OUTPUT", audit["blocking"]["shell_retirement"]["standalone"])
        self.assertIn("web exe", audit["blocking"]["default_promotion"]["rejections"])
        self.assertIn("native sharedlib direct", audit["blocking"]["default_promotion"]["targets"])
        self.assertEqual(audit["reviewed_tests"]["check FILE --json"],
                         {"case": "check boundary.gilt --json", "ticket": "09"})
        command = "check boundary.gilt --json"
        cases[command]["installed"] = cases[command]["installed"] | {"stdout": "{}", "matches": True}
        failed = comparison.audit(cases)
        self.assertEqual(failed["blocking"]["shell_retirement"]["production"]["check FILE --json"],
                         "failing")
        self.assertEqual(failed["blocking"]["default_promotion"]["production"]["check FILE --json"],
                         "failing")
        self.assertEqual(failed["inventory"]["production"]["check FILE --edition 1 --json"],
                         "passing")
