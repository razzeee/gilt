# Blood maintenance with and without model checking

Blood 0.0.21 passed all 16 first proposals. Two fresh sessions per task per
arm edited publication, retry after failure, recipient overflow protection or
the shape of the admission branch. No session needed a repair. The two arms
received identical prompts. The evaluator supplied the model and ran it only
in the second arm. The agent never saw the model or wrote proof code.

| Arm and tasks | First passes | Input | Output | Reasoning |
|---|---:|---:|---:|---:|
| Plain, search | 4/4 | 8,650 | 72 | 37 |
| Model, search | 4/4 | 8,654 | 68 | 22 |
| Plain, transfer | 4/4 | 8,492 | 135 | 44 |
| Model, transfer | 4/4 | 8,490 | 136 | 39 |

Each proposal passed 524,288 search decisions and 250 transfer balance pairs
on each of Linux x86-64 and WebAssembly in Node. Only one expression varied
per submission. The rest were reference implementations. Median elapsed time
including the request and grading was 8.24 seconds plain and 6.78 seconds with
the model. The extra test command itself took a median 0.36 seconds. Request
latency varied, so the end-to-end difference cannot establish a speedup.
Setup and model authoring were outside the token and time measurements.

## What the model caught

The [model](../benchmarks/blood-trials/model.blood) explores idle and loading
states at eight epochs. It models start, cancel, success and failure with and
without retry. It calls the submitted decision functions, checks their answers
against the rules and requires both `Proof.Proved` and 16 reachable states.
It also checks admission on 250 transfer inputs at the initial state. The
separate executable checks cover the balance updates. The model supplies the
controller transitions. It cannot establish that a real UI dispatches them.

The model rejected both ticket-7 exceptions and the missing overflow check
before the independent executable checks ran. Plain builds accepted all three
edits. The search edits passed the four public examples. The native oracle
caught all three defects. Both arms accepted the legal refactor.

After the frozen run, I moved the publication exception to ticket 8 and
then 255. Both passed the model. The native checker caught both and the Wasm
checker also caught 255. The caller must choose the modeled values. For this
small search domain the exhaustive executable checks covered more values
than the original model.

I then expanded the model to all 256 ticket values and 512 reachable states.
The [expanded model](../evidence/blood-maintenance/supplement-full-model.json)
accepted the reference in 1.15 seconds and rejected both exceptions. The
recorded substitutions apply simultaneously to integer literals starting at
`impl Model`, including range endpoints. These three checks were supplemental.
For transfers, neither the finite model nor the executable checks match the
[full-width source proofs](native-transfer-maintenance.md).

Blood matched the first-pass search results for Mojo, Rust, Elm, TypeScript,
Roc and Verus in the [earlier comparison](frontend-search-matrix.md). That run
sampled 100 search inputs per proposal. Its session context and output targets
differed. No cross-language speed or cost ranking follows from these counts.

## Reproduction

Use the [Blood build prerequisites](blood-comparison.md) and a fresh output
location without an existing `evidence/blood-maintenance` directory. Point
`BLOOD_WORK` at a scratch directory with `bench` and `model` subdirectories.
In `model` place the [v0.0.21 verify sources](https://github.com/anomalyco/blood/tree/v0.0.21/pkg/verify)
ending in `.blood`, excluding `*_tests.blood`, `verify_walks.blood` and
`package.blood`. The runner creates the local manifests. Run
`python3 scripts/blood_trials.py` for controls, then add `--trials` for fresh
sessions. The two supplemental checks changed the publication function
directly outside the frozen response filter.

[Frozen prompts, controls, responses and grades](../evidence/blood-maintenance/) ·
[Runner](../scripts/blood_trials.py)
