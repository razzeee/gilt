import contextlib
import io
import json
from pathlib import Path
import runpy
import subprocess
import sys
import unittest
from unittest.mock import patch


class BranchRepairTests(unittest.TestCase):
    def test_cli_reports_checks_for_each_mutation(self):
        script = Path(__file__).with_name("branch_repair.py")
        tool = Path("bin/gilt")

        def check(command, **kwargs):
            compiler, action, source, output = command
            self.assertEqual((compiler, action, source.name, output),
                             (tool.resolve(), "check", "policy.gilt", "--json"))
            text = source.read_text()
            contract, body = text.split("; ")
            self.assertEqual(contract, "fn decide(a: bool, b: bool, c: bool) -> bool "
                             "ensures result == if a == b { b && c } else { a || c }")
            if body == "{ if a == b { b && c } else { a || c } }":
                return subprocess.CompletedProcess(command, 0, '{"status":"passed"}')

            def span(prefix):
                start = text.index(prefix, text.index(";")) + len(prefix)
                return {"start": start, "end": start + 6}

            branch = {"guard": span("if "),
                      "selected": span("else { " if "a && c" in body else "b { ")}
            failure = {"status": "failed", "diagnostics": [{"branch": branch}]}
            return subprocess.CompletedProcess(command, 1, json.dumps(failure))

        stdout = io.StringIO()
        with patch.object(sys, "argv", [str(script), str(tool)]), \
                patch("subprocess.run", side_effect=check), contextlib.redirect_stdout(stdout):
            runpy.run_path(str(script), run_name="__main__")
        self.assertEqual([json.loads(line) for line in stdout.getvalue().splitlines()], [
            {"mutation": "a != b", "plain_checks": 1, "guided_checks": 1},
            {"mutation": "b || c", "plain_checks": 2, "guided_checks": 2},
            {"mutation": "a && c", "plain_checks": 3, "guided_checks": 2},
        ])
