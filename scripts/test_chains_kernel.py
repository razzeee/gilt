import unittest

from chains_kernel import process


class ChainsKernelTests(unittest.TestCase):
    def test_failed_chain_rolls_back_accounts_and_identity_history(self):
        initial = ([[1, 0, 10], [1, 0, 0], [1, 0, 0]], [])
        events = [([1, 0, 1, 1, 10], True), ([2, 1, 2, 1, 11], False),
                  ([1, 0, 2, 1, 10], False)]
        final, codes = process(initial, events)
        self.assertEqual(codes, [12, 4, 0])
        self.assertEqual(final, ([[1, 10, 10], [1, 0, 0], [1, 0, 10]], [[1, 0, 2, 1, 10]]))

    def test_later_members_see_tentative_credits_and_replays_are_noops(self):
        initial = ([[1, 0, 10], [1, 0, 0], [1, 0, 0]], [])
        first = [1, 0, 1, 1, 10]
        final, codes = process(initial, [(first, True), (first, True), ([2, 1, 2, 1, 10], False)])
        self.assertEqual(codes, [0, 6, 0])
        self.assertEqual(len(final[1]), 2)
        self.assertEqual(final[0][2], [1, 0, 10])

    def test_open_chain_is_not_executed_even_if_an_earlier_member_is_invalid(self):
        initial = ([[1, 0, 10], [1, 0, 0]], [])
        final, codes = process(initial, [([0, 9, 9, 9, 9], True), ([2, 0, 1, 1, 5], True)])
        self.assertEqual(final, initial)
        self.assertEqual(codes, [12, 13])
        self.assertEqual(process(initial, []), (initial, []))


if __name__ == '__main__':
    unittest.main()
