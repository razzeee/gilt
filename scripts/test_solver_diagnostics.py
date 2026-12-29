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
        sentinel = b"existing output\x00\xff"
        self.out.write_bytes(sentinel)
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
            ("sat", "sat\n", 0, "solver response"),
            ("sat", "sat\n(((input 2) 9))\n", 0, "solver response"),
            ("sat", "sat\n(((input 1) 7))\n(((input 1) 7))\n", 0, "solver response"),
            ("sat", "sat\n(((input 1) 18446744073709551616))\n", 0, "solver response"),
            ("sat", "sat\n(((input 01) 7))\n", 0, "solver response"),
            ("sat", "sat\n(((input 1) 07))\n", 0, "solver response"),
            ("sat", "sat\n(((input 1) -1))\n", 0, "solver response"),
            ("sat", "sat\n(((input 1) 7))\n(error)\n", 0, "solver response"),
            ("unsat\nunsat", "", 0, "solver response"),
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
                self.assertEqual(self.out.read_bytes(), sentinel)

        for expression, row in [
            ("arg(2)", ""),
            ("arg(2)", "(((input 2) 9)\n"),
            ("arg(2)", "(((input 1) 7))\n"),
            ("arg(1)", "(((input 1) 9))\n"),
        ]:
            with self.subTest(expression=expression, row=row):
                self.source.write_text(f"program {{ assert(arg(1) != 7 || {expression} != 7); }}")
                env = dict(self.env, GILT_Z3=str(solver), ANSWER="sat",
                           MODEL="sat\n(((input 1) 7))\n" + row, STATUS="0")
                result = run(self.tool, "runtime", self.source, "--verify", "--out", self.out, env=env)
                self.assertEqual(result.returncode, 2, result)
                self.assertIn("incomplete [proof-incomplete]", result.stderr)
                self.assertNotIn("cannot prove", result.stderr)
                self.assertNotIn("abstract model", result.stderr)
                self.assertFalse(self.called.exists())
                self.assertEqual(self.out.read_bytes(), sentinel)

    def test_runtime_model(self):
        for expression, model in [
            ("arg(1) != 7", "arg(1)=7"),
            ("arg(12) != 7 || arg(2) != 9", "arg(12)=7 arg(2)=9"),
            ("arg(1) != 7 || arg(1) != 7", "arg(1)=7"),
            ("arg(1) != 18446744073709551615", "arg(1)=18446744073709551615"),
            ("0", ""),
        ]:
            with self.subTest(expression=expression):
                self.source.write_text(f"program {{ assert({expression}); }}")
                result = run(self.tool, "runtime", self.source, "--verify", "--out", self.out,
                             env=self.env)
                self.assertEqual(result.returncode, 2, result)
                expected = "cannot prove assertion at byte 10"
                if model:
                    expected += "; abstract model (not replayed): " + model
                self.assertEqual(result.stderr, f"gilt: {self.source}: {expected}\n")
                self.assertFalse(self.called.exists())
                self.assertFalse(self.out.exists())
        self.source.write_text("program { assert(arg(1) == arg(1)); }")
        run(self.tool, "runtime", self.source, "--verify", env=self.env, check=True)

    def test_runtime_hash_failures(self):
        arguments = self.work / "arguments"
        arguments.write_text(f"{self.source}\n")
        for state in ("proof", "components", "evidence"):
            for status, code, reason in [
                (127, "missing-dependency", "missing sha256sum"),
                (126, "missing-dependency", "missing sha256sum"),
                (124, "proof-incomplete", "runtime hash timeout"),
                (1, "proof-incomplete", "cannot hash runtime inputs with sha256sum"),
            ]:
                with self.subTest(state=state, status=status):
                    result = run(self.tool.with_name("imperative"), state, str(status), "3",
                                 "runtime", *["0"] * 6, arguments, env=self.env, check=True)
                    self.assertEqual(result.stdout,
                                     f"exit 2\ngilt: {self.source}: incomplete [{code}]: {reason}\n")
                    self.assertEqual(result.stderr, "")
                    self.assertFalse(self.called.exists())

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
