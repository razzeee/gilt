import unittest

from application_kernel import transition


class ApplicationKernelTests(unittest.TestCase):
    def test_replay_after_intervening_transfers_preserves_history(self):
        state = ([[1, 0, 10], [1, 0, 0], [1, 0, 0]], [])
        request = [1, 0, 1, 1, 10]
        state, code = transition(state, request)
        self.assertEqual(code, 0)
        state, code = transition(state, [2, 1, 2, 1, 10])
        self.assertEqual(code, 0)
        self.assertEqual(transition(state, request), (state, 6))
        self.assertEqual(state[1], [request, [2, 1, 2, 1, 10]])
        for index, expected in [(1, 7), (2, 8), (3, 9), (4, 10)]:
            changed = request.copy()
            changed[index] = 99
            self.assertEqual(transition(state, changed), (state, expected))

    def test_rejection_does_not_reserve_identity_in_local_subset(self):
        state = ([[1, 0, 10], [1, 0, 0]], [])
        failed = [1, 1, 0, 1, 5]
        self.assertEqual(transition(state, failed), (state, 4))
        state, _ = transition(state, [2, 0, 1, 1, 10])
        state, code = transition(state, failed)
        self.assertEqual(code, 0)
        self.assertEqual(len(state[1]), 2)


if __name__ == '__main__':
    unittest.main()
