import json
import unittest

from application_changes import body_of
from application_tasks import TASKS, bases, seed
from assurance_routing import TASK_IDS, interface, prompt_for, schedule


class InterfaceContextTests(unittest.TestCase):
    def test_editable_bodies_and_contract_prefixes_survive(self):
        for arm in ('rust', 'verus'):
            for task in TASKS:
                if task['id'] not in TASK_IDS:
                    continue
                programs = seed(bases(arm), task, arm)
                shown = json.loads(prompt_for(task, arm, programs, {}, [], 0, 'interface'))['source']
                for target in task['allowed']:
                    file, function = target.split('::')
                    self.assertEqual(body_of(programs[file], function, arm),
                                     body_of(shown[file], function, arm))
                self.assertEqual(programs, seed(bases(arm), task, arm))

    def test_specs_and_contracts_are_not_omitted(self):
        code = '''pub open spec fn meaning(x: int) -> int { x + 1 }
pub fn helper(x: u64) -> (r: u64)
    requires x < 99,
    ensures r == meaning(x as int),
{
    x + 1
}
proof fn lemma()
    ensures true,
{
    assert(true);
}
'''
        shown = interface(code, [], 'verus')
        self.assertIn('spec fn meaning(x: int) -> int { x + 1 }', shown)
        self.assertIn('requires x < 99,', shown)
        self.assertIn('ensures r == meaning(x as int),', shown)
        self.assertIn('ensures true,', shown)
        self.assertNotIn('assert(true);', shown)
        self.assertNotIn('\n    x + 1\n', shown)

    def test_schedule_is_paired_and_fixed(self):
        entries = schedule()
        self.assertEqual(len(entries), 16)
        self.assertEqual(len({tuple(e.values()) for e in entries}), 16)


if __name__ == '__main__':
    unittest.main()
