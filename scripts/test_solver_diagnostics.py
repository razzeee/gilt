import json
import os
from pathlib import Path
import tempfile
import unittest

if __package__:
    from . import test_self_host
else:
    import test_self_host

run = test_self_host.run


class SolverDiagnostics(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        tmp = tempfile.TemporaryDirectory()
        cls.addClassCleanup(tmp.cleanup)
        cls.root = Path(tmp.name)
        stage = cls.root / "stage"
        run(test_self_host.ROOT / "bootstrap/gilt", "bootstrap", stage, cwd=cls.root, check=True)
        cls.tool = stage / "gilt-driver"

    def setUp(self):
        test_self_host.SelfHost.setUp(self)
        fallback = self.work / "gilt"
        fallback.write_text('#!/bin/sh\ntouch "$MARKER"\nexit 1\n')
        fallback.chmod(0o700)
        self.called = self.work / "called"
        self.env = dict(os.environ, PATH=f"{self.work}:{os.environ['PATH']}",
                        CC=str(fallback), MARKER=str(self.called))

    def test_incomplete_runtime_proof(self):
        self.source.write_text("program { assert(arg(1) != 7); }")
        solver = self.work / "solver"
        solver.write_text(
            '#!/bin/sh\nif [ "$1" = -version ]; then echo "Z3 version fixture"; exit; fi\n'
            'if grep -q get-value; then printf "%b" "$MODEL"; exit "$STATUS"; fi\n'
            'if [ "$STATUS" = 126 ]; then chmod -x "$0"; fi\necho "$ANSWER"\n')
        for answer, model, status, reason in [
            ("sat", "", 124, "Z3 solver timeout"),
            ("sat", "", 126, "missing-dependency"),
            ("sat", "sat\n(((input 1) 7))\n", 1, "solver response"),
            ("sat", "unknown\n(((input 1) 7))\n", 0, "solver returned unknown"),
            ("sat", "unknown\n(error \"model is not available\")\n", 1, "solver returned unknown"),
            ("sat", "unsat\n", 0, "solver response"),
            ("sat", "", 0, "solver response"),
            ("unknown", "", 0, "solver returned unknown"),
        ]:
            with self.subTest(answer=answer, model=model, status=status):
                solver.chmod(0o700)
                env = dict(self.env, GILT_Z3=str(solver), ANSWER=answer, MODEL=model, STATUS=str(status))
                result = run(self.tool, "runtime", self.source, "--verify", "--out", self.out, env=env)
                self.assertEqual(result.returncode, 2, result)
                self.assertIn("incomplete [", result.stderr)
                self.assertIn(reason, result.stderr)
                self.assertNotIn("cannot prove", result.stderr)
                self.assertNotIn("abstract model", result.stderr)
                self.assertFalse(self.called.exists())
                self.assertFalse(self.out.exists())

    def test_runtime_model(self):
        self.source.write_text("program { assert(arg(1) != 7); }")
        result = run(self.tool, "runtime", self.source, "--verify", "--out", self.out,
                     env=self.env)
        self.assertEqual(result.returncode, 2, result)
        self.assertIn("cannot prove assertion at byte 10; abstract model (not replayed): arg(1)=7", result.stderr)
        self.assertFalse(self.called.exists())
        self.assertFalse(self.out.exists())
        self.source.write_text("program { assert(arg(1) == arg(1)); }")
        run(self.tool, "runtime", self.source, "--verify", env=self.env, check=True)

    def test_unexecutable_compiler(self):
        self.source.write_text("program { print(1); }")
        compiler = self.work / "cc"
        compiler.touch()
        result = run(self.tool, "runtime", self.source, "--out", self.out,
                     env=dict(self.env, CC=str(compiler)))
        self.assertEqual(result.returncode, 2, result)
        self.assertIn("incomplete [missing-dependency]: missing C compiler: set CC", result.stderr)
        self.assertFalse(self.called.exists())
        self.assertFalse(self.out.exists())

    def test_unexecutable_modular_solver(self):
        self.source.write_text("fn keep(x:u8)->u8 ensures result==x; { x }")
        solver = self.work / "solver"
        solver.touch()
        result = run(self.tool, "prove", self.source, "--modular", "--json",
                     env=dict(self.env, GILT_Z3=str(solver)))
        self.assertEqual(result.returncode, 2, result)
        report = json.loads(result.stdout)
        self.assertEqual(report["status"], "incomplete")
        issue, = report["diagnostics"]
        self.assertEqual(issue["code"], "missing-dependency", issue)
        self.assertNotIn("counterexample", issue)
        self.assertFalse(self.called.exists())
