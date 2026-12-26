import unittest
from calibration import checked_body, hidden_cases, inputs, source
from calibration_tasks import TASKS, oracle, MAX


class CalibrationTests(unittest.TestCase):
    def test_rejects_contract_escape_and_trusted_verus_bypasses(self):
        for body in ["} fn fake() {", "assume(false); 0", "admit(); 0", "#[verifier::external_body] 0", "unsafe { 0 }", 'include!("hidden")', "0 // }"]:
            with self.assertRaises(ValueError):
                checked_body(body, "verus")

    def test_references_fit_proposal_surface(self):
        for task in TASKS:
            checked_body(task["reference"], "rust")
            checked_body(task.get("verus_reference", task["reference"]), "verus")

    def test_oracle_uses_unbounded_sum_and_retry_is_idempotent(self):
        self.assertFalse(oracle(TASKS[-1], ([MAX, 1], MAX)))
        state = oracle(TASKS[-2], (100, 1, 2, 30, True))
        self.assertEqual(state, [70, 2])
        self.assertEqual(oracle(TASKS[-2], (*state, 2, 30, True)), state)

    def test_corpus_is_reproducible_and_preserves_preconditions(self):
        for task in TASKS:
            self.assertEqual(hidden_cases(task), hidden_cases(task))
            self.assertGreater(len(hidden_cases(task)), 500)
        self.assertTrue(all(a <= b for a,b in hidden_cases(TASKS[0])))
        self.assertTrue(all(fee <= gross for gross,fee,_ in hidden_cases(TASKS[3])))

    def test_vector_encoding_and_templates_do_not_expose_reference(self):
        self.assertEqual(inputs([([], 0), ([3, 4], 8)]), "0  0\n2 3 4 8\n")
        self.assertNotIn(TASKS[-1]["reference"], source(TASKS[-1], "rust", TASKS[-1]["seed"]))


if __name__ == "__main__":
    unittest.main()
