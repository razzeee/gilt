import unittest

from application_changes import (apply_proposal, body_of, chunk, iterative_chains,
                                 merge, replace_body, reverse_reservations, structural_check)
from application_tasks import bases, seed, TASKS


class ApplicationChangeTests(unittest.TestCase):
    def test_body_edit_keeps_signature_contracts_and_neighbors(self):
        for arm in ('rust', 'verus'):
            source = bases(arm)['kernel']
            before = body_of(source, 'reservation_total', arm)
            modified = replace_body(source, 'reservation_total', reverse_reservations(arm), arm)
            restored = replace_body(modified, 'reservation_total', before, arm)
            # Body indentation is canonicalized; every non-body byte is preserved.
            from application_changes import body_span
            a, b = body_span(source, 'reservation_total', arm)
            c, d = body_span(restored, 'reservation_total', arm)
            self.assertEqual(source[:a], restored[:c])
            self.assertEqual(source[b:], restored[d:])
            self.assertEqual(body_of(restored, 'reservation_total', arm), before)

    def test_disjoint_chunks_commute_and_invalid_metadata_fails(self):
        for arm in ('rust', 'verus'):
            original = bases(arm)
            edits = [chunk(original, 'kernel::reservation_total', reverse_reservations(arm)),
                     chunk(original, 'chain::process_from', iterative_chains(arm))]
            allowed = [c['target'] for c in edits]
            combined = merge(original, edits, allowed, arm)
            self.assertEqual(combined, merge(original, list(reversed(edits)), allowed, arm))
            self.assertTrue(structural_check('reverse-reservations', combined, arm))
            self.assertTrue(structural_check('iterative-chains', combined, arm))
            self.assertFalse(structural_check('reverse-reservations', original, arm))
            self.assertFalse(structural_check('iterative-chains', original, arm))
            for bad in [[edits[0], edits[0]], [dict(edits[0], body='0')],
                        [dict(edits[0], base_sha256={})]]:
                with self.assertRaises(ValueError):
                    merge(original, bad, allowed, arm)

    def test_proof_bypasses_and_scope_escapes_rejected(self):
        original = bases('verus')
        for body in ['} fn bypass() {', 'assume(false); 0', '#[verifier::external_body] 0',
                     'proof { admit(); } 0']:
            with self.assertRaises(ValueError):
                apply_proposal(original, {'bodies': {'kernel::reservation_total': body}},
                               ['kernel::reservation_total'], 'verus')
        with self.assertRaises(ValueError):
            apply_proposal(original, {'bodies': {'kernel::apply': '0'}},
                           ['kernel::reservation_total'], 'verus')

    def test_compound_seeds_modify_both_named_bodies(self):
        for arm in ('rust', 'verus'):
            original = bases(arm)
            for task in TASKS[:2]:
                broken = seed(original, task, arm)
                for target in task['allowed']:
                    file, function = target.split('::')
                    self.assertNotEqual(body_of(original[file], function, arm),
                                        body_of(broken[file], function, arm))


if __name__ == '__main__':
    unittest.main()
