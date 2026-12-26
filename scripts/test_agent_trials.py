import unittest
from pathlib import Path
from agent_trials import body_span, candidate_source


class ProposalIsolationTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.source = (Path(__file__).resolve().parent.parent / "examples/transfer.proof").read_text()

    def test_only_designated_body_can_change(self):
        start, end = body_span(self.source, "debit")
        changed = candidate_source(self.source, "debit", "if authorized { sender } else { sender }")
        self.assertEqual(changed[:start], self.source[:start])
        self.assertTrue(changed.endswith(self.source[end:]))

    def test_scope_escapes_and_comments_are_rejected(self):
        for body in ["} fn injected() -> u8 { 0 } {", "sender // hide closing brace", "sender } { sender", "(sender}", "requires false; sender", "test hacked { true }", ""]:
            with self.subTest(body=body), self.assertRaises(ValueError):
                candidate_source(self.source, "debit", body)

    def test_nested_expressions_remain_valid_proposals(self):
        body = "if can_transfer(sender, recipient, amount, authorized) { (sender - amount) } else { sender }"
        self.assertIn(body, candidate_source(self.source, "debit", body))


if __name__ == "__main__":
    unittest.main()
