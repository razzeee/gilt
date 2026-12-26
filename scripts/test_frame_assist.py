import unittest

from frame_assist import propose


class FrameAssistTests(unittest.TestCase):
    def test_no_snapshot_means_no_proposal(self):
        self.assertIsNone(propose('let mut i = 0; while i < 4 invariant i <= 4, { i += 1; } i'))

    def test_false_fact_remains_an_obligation(self):
        body = 'let ghost before = model(out); while i < 4 invariant i <= 4, { out.values.set(i, 0); i += 1; } out'
        generated = propose(body)
        self.assertIn('before == model(out),', generated)
        self.assertIn('out.values.set(i, 0)', generated)
        self.assertNotIn('assume', generated)

    def test_proof_escape_not_accepted(self):
        with self.assertRaises(ValueError):
            propose('let ghost before = values@; while true invariant true, { assume(false); }')

    def test_unsupported_expression_is_not_guessed(self):
        self.assertIsNone(propose('let ghost before = custom(other); while true invariant true, { break; }'))


if __name__ == '__main__':
    unittest.main()
