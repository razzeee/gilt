import unittest

from accounts_kernel import MAX, transition


class AccountsKernelTests(unittest.TestCase):
    def test_sequential_shared_account_and_unrelated_frame(self):
        original = [[1, 0, 10], [1, 0, 0], [1, 0, 0], [2, 2, 3]]
        first, code = transition(original, [0, 1, 1, 10])
        self.assertEqual(code, 0)
        second, code = transition(first, [1, 2, 1, 7])
        self.assertEqual(code, 0)
        self.assertEqual(second, [[1, 10, 10], [1, 7, 10], [1, 0, 7], [2, 2, 3]])
        self.assertEqual(original[0], [1, 0, 10])

    def test_counter_capacity_even_with_sufficient_funds(self):
        state = [[1, 0, MAX], [1, MAX, MAX]]
        self.assertEqual(transition(state, [0, 1, 1, 1]), (state, 5))
        self.assertEqual(transition(state, [0, 1, 1, 0]), (state, 0))

    def test_documented_error_precedence_and_zero_alias(self):
        state = [[1, 0, 0], [2, MAX, MAX]]
        for request, code in [([2, 2, 9, 1], 1), ([0, 0, 9, 0], 2),
                              ([0, 1, 1, 1], 3)]:
            self.assertEqual(transition(state, request), (state, code))
        state = [[1, 0, 0], [1, MAX, MAX]]
        self.assertEqual(transition(state, [0, 1, 1, 1]), (state, 4))


if __name__ == '__main__':
    unittest.main()
