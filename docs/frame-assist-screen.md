# Checked snapshot assistance: engineering screen

## Result and next decision

The prototype repairs **four known failing Verus candidates**, and the verifier
rejects a deliberately false generated invariant. It has **not yet demonstrated
generalization**: all three new state-transformation references already verify
without the generated facts. No new model trials were launched on these fixtures.

Keep the Rust/Verus integration as a candidate, but do not claim reduced agent
cost from this screen or run a costly effectiveness study with a built-in ceiling.
Next, gather new loop failures from varied changes and test a broader checked
invariant assistant before freezing model trials. Prior failures remain development
controls, not independent evaluation examples.

## Implemented mechanism

`scripts/frame_assist.py` recognizes simple ghost snapshots of `variable@` or
`model(variable)` preceding a loop and proposes equalities in invariant lists.
This is bounded syntactic assistance, not a general Rust parser or static frame
analysis. It never emits assumptions. Shadowing, mutable sources and other invalid
facts can cause rejection; only full-program Verus acceptance licenses a result.
The screen is an offline proposer plus verifier harness, not yet a production
retry/fallback workflow.

New fixtures clear a suffix, raise a floor and clear a window in an owned vector
inside a state record. They preserve the generation field and unaffected elements.
Each has a Rust reference, a Verus reference, a wrong unchanged-state seed, 64
public cases and 512 hidden cases. Whole-domain source proofs remain distinct
from these finite execution checks.

For the negative control, the snapshot observes the mutable output. Clearing a
nonzero element invalidates its equality. The baseline verifies; adding that fact
fails verification. Thus the assistant cannot silently make an incorrect fact true.

## Development history retained

- `frame-assist-preflight-v1`: bare vectors, all references verify even without
  the proposed facts; false mutable-snapshot fact rejected.
- `frame-assist-preflight-v2`: record variant stopped on an invalid visibility
  annotation (`open` without `pub`). This is a compilation failure, not a proof
  result; its artifacts remain retained.
- `frame-assist-preflight-v3`: corrected record model, still no missing-fact benefit.
- `frame-assist-preflight-v4`: record model also preserves generation, still no
  missing-fact benefit. These changes preceded any new measured model outcomes.
- `frame-assist-screen-v1`: source-bound final screen plus all four prior failing
  iterative-chain candidates as explicit known-positive controls. Each full
  application verifies after assistance and passes 1,288 execution snapshots.

Known controls come from both conditions and repetitions of assurance-routing-v1.
The new generation/collection tasks are assistant-authored and closely related;
they are not an independently designed held-out effectiveness suite. Their lack
of benefit constrains this specific mechanism, not all possible proof automation.

## Cost and reproduction

The screen retains baseline and augmented compile/proof times and execution time;
both verification attempts count as work. Model usage is zero for this screen.
Implementation effort was not prospectively timed, so amortized setup cost is
unknown. No latency or token-saving claim follows from repairing known candidates.

Run:

```sh
python3 scripts/frame_benchmark.py --out <new-directory> \
  --verus /tmp/opencode/durable-verus-toolchain/verus-x86-linux \
  --toolchain /home/razze/.rustup/toolchains/1.98.1-x86_64-unknown-linux-gnu \
  --known-controls evidence/assurance-routing-v1
python3 scripts/audit_frame_screen.py evidence/frame-assist-screen-v1
```

The audit verifies frozen source hashes, generated-source correspondence, new-task
outputs and proof acceptance/rejection, and the exact assisted edit of the known
control sources. It checks known-control execution success/count; their full
snapshot oracle comparison was performed by the application evaluator during the
screen. All evidence remains in `evidence/frame-assist-screen-v1/`.
