import unittest

from accounts_kernel import MAX
from pending_kernel import process, totals, transition, valid


class PendingKernelTests(unittest.TestCase):
    def setUp(self):
        self.initial = ([[1, 0, 100], [1, 0, 0], [1, 0, 0]], [], [])

    def test_pending_credits_cannot_fund_another_transfer(self):
        state, code = transition(self.initial, [1, 1, 0, 0, 1, 1, 80])
        self.assertEqual(code, 0)
        self.assertEqual(totals(state), ([80, 0, 0], [0, 80, 0]))
        self.assertEqual(transition(state, [2, 0, 0, 1, 2, 1, 1]), (state, 4))
        self.assertEqual(transition(state, [2, 0, 0, 0, 2, 1, 21]), (state, 4))

    def test_partial_post_releases_remainder_and_keeps_history_immutable(self):
        creation = [1, 1, 0, 0, 1, 1, 80]
        resolution = [2, 2, 1, 0, 0, 0, 30]
        state, _ = transition(self.initial, creation)
        state, code = transition(state, resolution)
        self.assertEqual(code, 0)
        self.assertEqual(state, ([[1, 30, 100], [1, 0, 30], [1, 0, 0]],
                                 [creation, resolution], [2, 1]))
        self.assertEqual(totals(state), ([0, 0, 0], [0, 0, 0]))
        self.assertEqual(transition(state, resolution), (state, 6))
        self.assertEqual(transition(state, [3, 3, 1, 0, 0, 0, 0]), (state, 19))
        state, code = transition(state, [4, 0, 0, 0, 2, 1, 70])
        self.assertEqual(code, 0)
        self.assertTrue(valid(state))

    def test_zero_post_differs_from_full_post_sentinel(self):
        state, _ = transition(self.initial, [1, 1, 0, 0, 1, 1, 80])
        zero, _ = transition(state, [2, 2, 1, 0, 0, 0, 0])
        full, _ = transition(state, [2, 2, 1, 0, 0, 0, MAX])
        self.assertEqual(zero[0], self.initial[0])
        self.assertEqual(full[0], [[1, 80, 100], [1, 0, 80], [1, 0, 0]])
        self.assertEqual(zero[2], [2, 1])

    def test_chain_failure_restores_reservation_status_and_resolution_identity(self):
        state, _ = transition(self.initial, [1, 1, 0, 0, 1, 1, 80])
        failed, codes = process(state, [([2, 2, 1, 0, 0, 0, 30], True),
                                        ([3, 0, 0, 1, 2, 1, 31], False)])
        self.assertEqual(failed, state)
        self.assertEqual(codes, [12, 4])
        voided, code = transition(failed, [2, 3, 1, 0, 0, 0, 0])
        self.assertEqual(code, 0)
        self.assertEqual(voided[2], [3, 1])

    def test_incoming_reservation_protects_credit_counter_capacity(self):
        state = ([[1, 0, MAX], [1, MAX-1, MAX-1]], [], [])
        state, _ = transition(state, [1, 1, 0, 0, 1, 1, 1])
        self.assertEqual(transition(state, [2, 0, 0, 0, 1, 1, 1]), (state, 5))
        state, code = transition(state, [3, 2, 1, 0, 0, 0, MAX])
        self.assertEqual(code, 0)
        self.assertEqual(state[0][1][2], MAX)


if __name__ == '__main__':
    unittest.main()
