import json
import unittest

from broad_proof_trials import proposal, structure
from broad_proof_tasks import TASKS


class ContractBoundaryTests(unittest.TestCase):
    def test_precondition_injection_rejected(self):
        for clause in ('true, requires false', 'true; requires false', 'true, ensures false'):
            with self.assertRaises(ValueError):
                proposal(json.dumps(dict(body='values',ensures=clause)),'author')

    def test_proof_escape_rejected_in_contract(self):
        with self.assertRaises(ValueError):
            proposal(json.dumps(dict(body='values',ensures='assume(false)')),'author')

    def test_supplied_contract_is_not_editable(self):
        with self.assertRaises(ValueError):
            proposal(json.dumps(dict(body='values',ensures='true')),'supplied')

    def test_references_match_structure(self):
        for task in TASKS:
            self.assertTrue(structure(task,task['reference']))
        self.assertFalse(structure(TASKS[0],'values'))
        self.assertFalse(structure(TASKS[1],'while false { } while false { } values'))


if __name__=='__main__':
    unittest.main()
