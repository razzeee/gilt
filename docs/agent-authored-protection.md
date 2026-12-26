# What agents protected when they wrote the checks

All 22 first proposals passed their own checks and the independent evaluation.
The difference appeared when I kept each proposal's checks and replaced its
implementation with deliberately faulty versions. Verus caught 68 of 68 across
the three tasks. Blood caught 64. Its four misses were two exceptions repeated
after a requirement change. No agent wrote those defects.

## Results

Each row covers one initial proposal and one revision. Counts in the two
defect columns refer to the same defect families in each version. Token pairs
are model input / output. Seconds include the request and its public checks.
They exclude setup, hidden evaluation and supplemental runs.

| Task | Approach | Initial defects caught | Revised defects caught | Initial tokens | Revision tokens | Initial / revision seconds |
|---|---|---:|---:|---:|---:|---:|
| Search | TypeScript | 11/12 | 11/12 | 2,229 / 561 | 2,799 / 697 | 16.64 / 16.91 |
| Search | Blood | 11/12 | 11/12 | 2,286 / 288 | 2,586 / 357 | 10.13 / 11.59 |
| Search | Verus | 12/12 | 12/12 | 2,225 / 259 | 2,505 / 316 | 14.86 / 39.06 |
| Search | gilt-web | 12/12 | 12/12 | 2,240 / 248 | 2,507 / 307 | 35.92 / 10.04 |
| Transfer | Rust | 7/8 | 7/8 | 2,260 / 285 | 2,526 / 339 | 23.08 / 10.24 |
| Transfer | Blood | 7/8 | 7/8 | 2,261 / 276 | 2,520 / 310 | 10.42 / 10.39 |
| Transfer | Verus | 8/8 | 8/8 | 2,211 / 137 | 2,344 / 147 | 10.83 / 9.69 |
| Transfer | gilt | 8/8 | 8/8 | 2,205 / 137 | 2,346 / 147 | 7.41 / 5.60 |
| Ledger | Rust | 13/14 | 13/14 | 2,354 / 916 | 3,254 / 964 | 23.64 / 21.87 |
| Ledger | Blood | 14/14 | 14/14 | 2,355 / 802 | 3,146 / 870 | 21.30 / 22.21 |
| Ledger | Verus | 14/14 | 14/14 | 2,301 / 251 | 2,559 / 256 | 11.78 / 11.93 |

Across the six matched submissions Blood used 15,154 input, 2,903 output and
108 reasoning tokens. Verus used 14,145 input, 1,366 output and 118 reasoning
tokens. The ledger accounts for 1,165 of the 1,537 extra Blood output tokens.
Blood and Rust had to spell out test inputs. Verus quantified over the inputs.
No repair was necessary and every protection accepted its correct reference.
One session per cell and varying request times preclude a speed ranking.

## What changed and what escaped

- Search starts, supersedes, cancels and processes successful or failed
  completions. A matching retry keeps the search active. The revision clears
  the last payload on cancellation and matching retry. Each version passed
  15,000 independent input combinations. The Blood agent chose tickets
  `[0, 1, 255]`. Both it and the TypeScript tests missed a rule suppressing
  publication for ticket 7. After grading I added only 7 to the Blood ticket
  list. Both [original](../evidence/search-author/blood-0/supplement.json)
  and [revised](../evidence/search-author/blood-1/supplement.json) models
  then rejected the defect and accepted the correct code. The run exercises a
  pure transition with caller-issued tickets. It excludes browser dispatch,
  ticket allocation, payload strings, scheduling and rendering.
- Transfer handles full-width authorization, debit, credit and rejection.
  The revision rejects transfers of zero. Blood and Rust missed a denial of
  valid transfers of amount 7. The native checks used 250 combinations per
  version. The original gilt independently proved the reference
  requirements against the proposed implementation. Its native checker cannot
  exhaust this domain.
- The ledger charges one fee, rejects stale sequence numbers and preserves all
  fields on rejection. The revision rejects empty batches while allowing
  nonempty batches of zeros. Blood caught all seeded defects using 17 initial
  and 19 revised cases. Rust missed the amount-7 exception. The financial
  evidence calls that exception `ticket-7` in both tasks.

The ledger proposals received the sum, overflow flag and emptiness of a batch.
The independent evaluator computed them from the original variable-length
trace inputs. I also [replayed](../scripts/author_replay.py) the raw batches
through native adapters for all six solutions. Each matched all 1,648 snapshots
in 106 histories. The Verus adapter reused the proved batch fold and checked
the full ledger postconditions for each version, with 6 verified and 0 errors.
The first supplemental Verus compile exceeded 45 seconds. The unchanged
source passed with a 150-second limit. The adapters and fold were outside the
agent cost. None of these checks proves compilation or durable storage.

## Scope and reproducibility

I froze prompts, controls, runner hashes and defect families separately before
the [search](../evidence/search-author/freeze.json) and
[financial](../evidence/finance-author/freeze.json) proposals. Each fresh
tool-denied session received natural-language rules, a signature and a
restricted JSON expression format. Revisions received the preceding solution.
One repair was available on public rejection. The independent results and
mutations stayed hidden. Each protection was evaluated against a canonical
implementation and one faulty implementation per defect, so the checks were
identical across candidates within a task. The mutations test selected
requirements. Passing every mutation cannot establish specification completeness.

The agents authored the transition expressions and checks. TypeScript supplied
concrete examples. Rust supplied cases and predicates. Blood supplied the
search action domains and invariant, and concrete cases and predicates for
finance. The runner supplied the [search exploration](../benchmarks/search-author/model.in)
and [financial exploration](../benchmarks/search-author/finance.in) code.
The latter checks each chosen case as one action, without exploring arbitrary
financial histories. Verus, gilt-web and gilt supplied postconditions
through the same expression interface. This measures authoring within an
existing toolchain. It excludes building a verifier, integration and unrestricted
proof programming. Search ran as JavaScript for TypeScript and gilt-web, and
natively for Blood and Verus.

The [search runner](../scripts/search_author.py) and
[financial runner](../scripts/finance_author.py) use `controls`, `trials` and
`audit` in that order, in a checkout without previous result directories.
Use the repository's existing benchmark tools and set `AUTHOR_WORK` to a
private scratch directory containing Blood 0.0.21, the
[sandbox launcher](../benchmarks/search-author/run) and a `model` directory
with the [verify sources](blood-maintenance.md#reproduction) and a package
manifest `Package { name: "verify", version: "0.1.0" }`. Run the replay script
after the financial audit. Raw prompts, responses, usage and grades are under
[search-author](../evidence/search-author/) and
[finance-author](../evidence/finance-author/).
