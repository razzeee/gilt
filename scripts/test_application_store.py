from copy import deepcopy
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

from application_store import NativeEngine, Store, STAGES, canonical, digest
from build_application_engine import build
from pending_kernel import process, snapshot

ACCOUNTS = [[1, 0, 100], [1, 0, 0], [1, 0, 0]]
CREATE = [[[1, 1, 0, 0, 1, 1, 80], False]]
POST = [[[2, 2, 1, 0, 0, 0, 30], False]]
VOID = [[[3, 3, 1, 0, 0, 0, 0], False]]
FAILED = [[[2, 2, 1, 0, 0, 0, 30], True], [[3, 0, 0, 1, 2, 1, 31], False]]
WORKER = '''
import json,os,sys
from application_store import NativeEngine, Store
engine, directory, identity, events, stage = sys.argv[1:]
def fault(current):
    if current == stage: os._exit(73)
with Store(directory, NativeEngine(engine)) as store:
    store.submit(identity, json.loads(events), fault)
'''


class ApplicationStoreTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.build_directory = tempfile.TemporaryDirectory(prefix='application-engine-')
        cls.executable = Path(os.environ['APPLICATION_ENGINE']).resolve() if 'APPLICATION_ENGINE' in os.environ else build(Path(cls.build_directory.name)/'build')
        cls.engine = NativeEngine(cls.executable)

    @classmethod
    def tearDownClass(cls):
        cls.build_directory.cleanup()

    def setUp(self):
        self.temporary = tempfile.TemporaryDirectory(prefix='application-journal-')
        self.addCleanup(self.temporary.cleanup)
        self.root = Path(self.temporary.name)

    def initialize(self, name='journal', accounts=None):
        directory = self.root/name
        directory.mkdir()
        with Store(directory, self.engine) as store:
            store.initialize(ACCOUNTS if accounts is None else accounts)
        return directory

    def child(self, directory, identity, events, stage=''):
        environment = dict(os.environ, PYTHONPATH=str(Path('scripts').resolve()))
        return subprocess.Popen([sys.executable, '-c', WORKER, str(self.executable),
                                 str(directory), identity, json.dumps(events), stage],
                                env=environment, stdout=subprocess.PIPE, stderr=subprocess.PIPE)

    def assert_child(self, child, expected):
        stdout, stderr = child.communicate(timeout=30)
        self.assertEqual(child.returncode, expected, (stdout, stderr))

    def test_receipts_and_recovery_match_kernel_after_partial_post(self):
        directory = self.initialize()
        state = (deepcopy(ACCOUNTS), [], [])
        for identity, events in [('create', CREATE), ('post', POST), ('void-after-post', VOID)]:
            state, codes = process(state, events)
            with Store(directory, self.engine) as store:
                self.assertEqual(store.submit(identity, events), snapshot(state, codes))
            with Store(directory, self.engine) as store:
                self.assertEqual(store.snapshot(), snapshot(state, codes))
        with Store(directory, self.engine) as store:
            current = store.snapshot()
            old = store.submit('create', CREATE)
            self.assertNotEqual(old, current)
            self.assertEqual(store.snapshot(), current)
            old.clear()
            self.assertTrue(store.submit('create', CREATE))
            with self.assertRaises(ValueError):
                store.submit('create', POST)

    def test_failed_chain_restores_status_and_discards_tentative_ids(self):
        directory = self.initialize()
        with Store(directory, self.engine) as store:
            store.submit('create', CREATE)
            result = store.submit('failed', FAILED)
            self.assertEqual(result[:3], [2, 12, 4])
        with Store(directory, self.engine) as store:
            result = store.submit('void', [[[2, 3, 1, 0, 0, 0, 0], False]])
            self.assertEqual(result[:2], [1, 0])
            self.assertEqual(store.submit('failed', FAILED)[:3], [2, 12, 4])

    def test_publication_errors_require_reopen_and_retry_once(self):
        for stage in STAGES:
            with self.subTest(stage=stage):
                directory = self.initialize(stage)
                with Store(directory, self.engine) as store:
                    store.submit('create', CREATE)
                    def fault(current):
                        if current == stage:
                            raise OSError('injected')
                    with self.assertRaises(OSError):
                        store.submit('post', POST, fault)
                    with self.assertRaises(RuntimeError):
                        store.snapshot()
                    with self.assertRaises(RuntimeError):
                        store.submit('post', POST)
                with Store(directory, self.engine) as store:
                    self.assertEqual(len(store.records), 3 if stage in STAGES[4:] else 2)
                    first = store.submit('post', POST)
                    self.assertEqual(first, store.submit('post', POST))
                    self.assertEqual(len(store.records), 3)
                with Store(directory, self.engine) as store:
                    self.assertEqual(store.snapshot(), first)

    def test_process_death_at_each_boundary_releases_lock_and_recovers(self):
        for label, events in [('post', POST), ('void', VOID), ('failed-chain', FAILED)]:
            for stage in STAGES:
                with self.subTest(operation=label, stage=stage):
                    directory = self.initialize(label+'-'+stage)
                    state, _ = process((deepcopy(ACCOUNTS), [], []), CREATE)
                    state, codes = process(state, events)
                    expected = snapshot(state, codes)
                    with Store(directory, self.engine) as store:
                        store.submit('create', CREATE)
                    self.assert_child(self.child(directory, label, events, stage), 73)
                    with Store(directory, self.engine) as store:
                        self.assertEqual(len(store.records), 3 if stage in STAGES[4:] else 2)
                        result = store.submit(label, events)
                        self.assertEqual(result, expected)
                        self.assertEqual(store.submit(label, events), expected)
                        self.assertEqual(len(store.records), 3)

    def test_independent_chain_success_and_open_tail_survive_reopen(self):
        directory = self.initialize()
        events = [
            [[1, 0, 0, 0, 1, 1, 90], True],
            [[2, 0, 0, 1, 2, 1, 91], False],
            [[3, 1, 0, 0, 2, 1, 70], False],
            [[4, 3, 3, 0, 0, 0, 0], True],
        ]
        state, codes = process((deepcopy(ACCOUNTS), [], []), events)
        self.assertEqual(codes, [12, 4, 0, 13])
        expected = snapshot(state, codes)
        with Store(directory, self.engine) as store:
            self.assertEqual(store.submit('mixed', events), expected)
        with Store(directory, self.engine) as store:
            self.assertEqual(store.snapshot(), expected)
            self.assertEqual(store.submit('mixed', events), expected)

    def test_initialization_interruption(self):
        for stage in STAGES:
            directory = self.root/stage
            directory.mkdir()
            with Store(directory, self.engine) as store:
                def fault(current):
                    if current == stage:
                        raise OSError('injected')
                with self.assertRaises(OSError):
                    store.initialize(ACCOUNTS, fault)
            with Store(directory, self.engine) as store:
                if stage in STAGES[:4]:
                    store.initialize(ACCOUNTS)
                self.assertEqual(len(store.records), 1)

    def test_semantic_corruption_rejects_even_with_new_checksum(self):
        directory = self.initialize()
        with Store(directory, self.engine) as store:
            store.submit('create', CREATE)
        path = directory/'00000000000000000001.json'
        record = json.loads(path.read_text())
        record['payload']['snapshot'][-1] = 3  # active reservation forged as voided
        record['digest'] = digest(record['payload'])
        path.write_bytes(canonical(record))
        with self.assertRaisesRegex(ValueError, 'native transition replay'):
            Store(directory, self.engine)

    def test_gap_unknown_entry_and_wrong_binary_rejected(self):
        for case in ('gap', 'unknown', 'engine'):
            directory = self.initialize(case)
            with Store(directory, self.engine) as store:
                store.submit('create', CREATE)
            if case == 'gap':
                (directory/'00000000000000000000.json').unlink()
            elif case == 'unknown':
                (directory/'unrecognized').touch()
            else:
                path = directory/'00000000000000000001.json'
                record = json.loads(path.read_text())
                record['payload']['engine'] = '0'*64
                record['digest'] = digest(record['payload'])
                path.write_bytes(canonical(record))
            with self.assertRaises(ValueError):
                Store(directory, self.engine)

    def test_concurrent_writers_do_not_lose_updates_or_duplicate_receipts(self):
        directory = self.initialize()
        writers = [self.child(directory, f'batch-{i}', [[[i+1, 0, 0, 0, 1, 1, 1], False]])
                   for i in range(8)]
        for writer in writers:
            self.assert_child(writer, 0)
        duplicate = [[[99, 1, 0, 0, 2, 1, 10], False]]
        writers = [self.child(directory, 'shared', duplicate) for _ in range(4)]
        for writer in writers:
            self.assert_child(writer, 0)
        with Store(directory, self.engine) as store:
            self.assertEqual(len(store.records), 10)
            result = store.snapshot()
            self.assertEqual(result[3:8], [1, 8, 100, 10, 0])

    def test_validation_precedes_publication_and_full_width_is_lossless(self):
        maximum = (1 << 128)-1
        directory = self.initialize(accounts=[[1, 0, maximum], [1, 0, 0]])
        with Store(directory, self.engine) as store:
            for bad in [[[[True, 1, 0, 0, 1, 1, 1], False]],
                        [[[1, 1, 0, 0, 1, 1, maximum+1], False]],
                        [[[1, 1, 0, 0, 1, 1, 1], 1]]]:
                with self.assertRaises(ValueError):
                    store.submit('bad', bad)
            self.assertEqual(len(store.records), 1)
            store.submit('create', [[[1, 1, 0, 0, 1, 1, maximum], False]])
            result = store.submit('post', [[[2, 2, 1, 0, 0, 0, maximum], False]])
            self.assertIn(maximum, result)
        with Store(directory, self.engine) as store:
            self.assertEqual(store.snapshot(), result)


if __name__ == '__main__':
    unittest.main()
