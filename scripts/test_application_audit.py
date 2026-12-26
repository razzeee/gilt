import json
from pathlib import Path
import tempfile
import unittest

from audit_application_calibration import preflight_inventory, require_seed_rejection


class ApplicationAuditTests(unittest.TestCase):
    def test_deleted_or_duplicated_preflight_cannot_pass_vacuously(self):
        tasks = [{'id': 'repair', 'kind': 'repair'}, {'id': 'refactor', 'kind': 'refactor'}]
        records = [dict(arm=arm, kind=kind, task=task)
                   for arm in ('rust', 'verus')
                   for kind, task in [('reference', 'repair'), ('reference', 'refactor'),
                                      ('seed', 'repair'), ('composition', None)]]
        preflight_inventory(records, tasks)
        for corrupted in [[], records[:-1], records[:-1] + [records[0]], records + [records[0]]]:
            with self.assertRaises(ValueError):
                preflight_inventory(corrupted, tasks)

    def test_compiler_error_does_not_establish_mutation_detection(self):
        with tempfile.TemporaryDirectory() as tmp:
            directory = Path(tmp)
            def build(code, stdout='', stderr=''):
                (directory/'build.json').write_text(json.dumps(dict(exit=code, stdout=stdout, stderr=stderr)))
            build(1, stderr='error: cannot find value in this scope')
            for arm in ('rust', 'verus'):
                with self.assertRaises(ValueError):
                    require_seed_rejection(directory, arm)
            build(1, stdout='verification results:: 38 verified, 1 errors\n')
            require_seed_rejection(directory, 'verus')
            build(0)
            require_seed_rejection(directory, 'rust')
            with self.assertRaises(ValueError):
                require_seed_rejection(directory, 'verus')


if __name__ == '__main__':
    unittest.main()
