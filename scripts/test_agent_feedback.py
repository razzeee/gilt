import unittest
from agent_trials import public_feedback


class FeedbackTests(unittest.TestCase):
    def test_compact_feedback_preserves_failures_and_counterexamples(self):
        report = {
            "status": "failed", "tests_passed": 4,
            "diagnostics": [{"code": "overflow", "message": "bad operation", "counterexample": {"x": 255}}],
            "functions": [{"name": "good", "status": "verified"}, {"name": "bad", "status": "failed"}],
            "solver": "metadata", "source_sha256": "metadata", "elapsed_ms": 2,
        }
        compact = public_feedback(report, True)
        self.assertEqual(compact["diagnostics"], report["diagnostics"])
        self.assertEqual(compact["status"], "failed")
        self.assertEqual(compact["failed_functions"], [{"name": "bad", "status": "failed"}])
        self.assertNotIn("source_sha256", compact)
        self.assertIs(public_feedback(report, False), report)

    def test_inconclusive_is_not_rewritten_as_success(self):
        report = {"status": "failed", "diagnostics": [{"code": "contract-insufficient"}],
                  "functions": [{"name": "caller", "status": "inconclusive"}]}
        compact = public_feedback(report, True)
        self.assertEqual(compact["status"], "failed")
        self.assertEqual(compact["failed_functions"][0]["status"], "inconclusive")


if __name__ == "__main__":
    unittest.main()
