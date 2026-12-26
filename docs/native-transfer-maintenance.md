# Native transfer maintenance

Two edits, two fresh sessions per edit per available language. The first
restored the missing recipient-capacity check. The second replaced the correct
admission expression with an explicit rejection branch and the equivalent
comparison `recipient <= MAX - amount`. Only the admission expression could
change. The debit, credit and mathematical conservation requirements stayed
fixed. The refactor prompt specified the desired branch and comparison.

| Arm | First proposals verified within deadline | First proposals verified including unchanged rechecks | First-proposal input / output tokens |
|---|---:|---:|---:|
| Original gilt | 4/4 | 4/4 | 8,488 / 133 |
| Rust + Verus | 2/4 | 4/4 | 8,456 / 108 |
| Rattle | Unrun | Unrun | Unmeasured |

Both tools accepted the references and legal refactors and rejected the same
overflow mutant. Proof-lang replayed the failing transfer: sender 1, recipient
`u64::MAX`, amount 1, authorized. Verus identified the failed admission
postcondition. Both Verus overflow proposals hit the grading timeout; both
repair requests failed in transport. The original expressions passed unchanged
when graded individually. These timeouts do not establish a verifier-speed
difference: the timed command included native compilation and the host was under
memory pressure. Elapsed times and diagnostics are in the individual grades.

Each successful proof covered the full source policy across all 2^193 inputs.
Proof-lang also ran its seven source examples. For each successful Verus build,
the executable agreed with an independent mathematical oracle on 250 boundary
combinations. Neither result proves the compiled binary correct for every input.

This run supplied the contracts. Proof-lang reused its transfer specification;
Verus needed a new admission specification, transfer postconditions and native
driver, but no handwritten proof lemmas. Setup and authoring were not metered.
The token counts exclude setup and the failed repair requests, whose total usage
is unknown. These two small edits do not distinguish agent productivity.

The unchanged variable-length Verus ledger reverified with 6 verified and 0
errors. The [ledger experiment](ledger-experiment.md) records the earlier native
driver checks. Original gilt has no variable-length collections or loops.

No Rattle toolchain was installed. Its [source build instructions](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/README.md#building-from-source)
call for 32 GiB RAM. The available AVX2 Linux host had 15 GiB RAM and effectively
no free swap. The alternate build volume passed its storage preflight. Neither
Rattle workload was run, so there is no Rattle cost measurement or executable
theorem for this policy.

[Frozen schedule and evidence](../evidence/native-transfer-maintenance/) ·
[Verus transfer](../examples/verus/transfer.rs) ·
[Trial runner](../scripts/native_transfer_trials.py)
