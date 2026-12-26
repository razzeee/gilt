import hashlib
import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import compare_solvers as comparison


class CompareSolvers(unittest.TestCase):
    def test_hashes_and_replay(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            function = {
                "name": "broken",
                "non_vacuity": "sat",
                "counterexample_query": "sat",
                "counterexample_replayed": False,
            }
            query = b"(set-option :timeout 5000)\n(check-sat)\n"
            hashes = {}
            for kind in ("reachable", "violation"):
                name = f"broken.{kind}.smt2"
                (root / name).write_bytes(query)
                hashes[name] = hashlib.sha256(query).hexdigest()
            report = {
                "proof_mode": "inline",
                "functions": [function],
                "query_sha256": hashes,
            }
            path = root / "report.json"
            path.write_text(json.dumps(report))
            with self.assertRaisesRegex(ValueError, "unreplayed"):
                list(comparison.obligations(root))
            function["counterexample_replayed"] = True
            path.write_text(json.dumps(report))
            with patch.object(
                comparison, "measure", return_value={"answer": "sat", "ns": 1}
            ) as solve:
                rows = comparison.compare(root, "z3", "cvc5", 2)
                self.assertTrue(all(row["matched"] for row in rows))
                self.assertEqual(solve.call_count, 8)
                self.assertTrue(
                    all(
                        call.args[1] == b"(check-sat)\n"
                        for call in solve.call_args_list
                    )
                )
                for answer in ["unknown", "timeout", "unsupported", "unsat", "error"]:
                    solve.return_value = {"answer": answer}
                    rows = comparison.compare(root, "z3", "cvc5", 1)
                    self.assertFalse(
                        any(row["matched"] or row["median_ns"] for row in rows)
                    )
            (root / "broken.violation.smt2").write_bytes(b"(check-sat)")
            with self.assertRaisesRegex(ValueError, "hash"):
                list(comparison.obligations(root))
