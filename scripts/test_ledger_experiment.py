import unittest
from pathlib import Path
from ledger_experiment import MAX, body_of, replace_body, merge_chunks, sha, oracle, encode, hidden_traces
from ledger_experiment import reverse_body
from audit_ledger import reverse_index_evidence


class LedgerTests(unittest.TestCase):
    def test_oracle_is_atomic_and_retry_safe(self):
        state=[100,20,0,0]
        request=(1,True,False,False,3,[10,20])
        next_state,accepted=oracle(state,request)
        self.assertTrue(accepted)
        self.assertEqual(next_state,[67,50,3,1])
        self.assertEqual(oracle(next_state,request),(next_state,False))
        self.assertEqual(oracle(state,(1,True,True,False,3,[10,20])),(state,False))
        self.assertEqual(oracle(state,(1,True,False,False,3,[60,60])),(state,False))
        self.assertEqual(oracle([MAX,0,0,0],(1,True,False,False,0,[MAX,MAX])),([MAX,0,0,0],False))

    def test_fee_for_empty_batch_is_explicit(self):
        self.assertEqual(oracle([3,0,0,0],(1,True,False,False,3,[])),([0,0,3,1],True))

    def test_chunk_rejection_and_immutable_specs(self):
        base=Path('examples/verus/ledger.rs').read_text()
        body=body_of(base,'apply_batch')
        chunk={'target':'apply_batch','body':body,'body_sha256':sha(body),'base_sha256':sha(base)}
        merged=merge_chunks(base,[chunk])
        self.assertEqual(merged[:merged.index('// BEGIN apply_batch')],base[:base.index('// BEGIN apply_batch')])
        for chunks in [[chunk,chunk],[dict(chunk,body='0')],[dict(chunk,base_sha256='wrong')]]:
            with self.assertRaises(ValueError):
                merge_chunks(base,chunks)
        with self.assertRaises(ValueError):
            replace_body(base,'apply_batch','} fn escaped() {')

    def test_hidden_corpus_snapshots_are_deterministic(self):
        self.assertEqual(hidden_traces(),hidden_traces())
        stdin,snapshots=encode(hidden_traces())
        self.assertEqual(len(stdin.splitlines()),106)
        self.assertEqual(len(snapshots),1648)

    def test_reverse_refactor_audit_distinguishes_forward_and_reverse(self):
        for verus in (False,True):
            self.assertTrue(reverse_index_evidence(reverse_body(verus))['matched'])
        source=Path('examples/verus/ledger_rust.rs').read_text()
        self.assertFalse(reverse_index_evidence(body_of(source,'batch_total'))['matched'])


if __name__=='__main__':
    unittest.main()
