# Six-task Rust / Verus / gilt calibration

## Observed result

Completed two repetitions per supported task/arm: **32 actual trials and 36
proposals**, plus four explicitly unsupported gilt cells. All supported
trials passed hidden evaluation; there were no false example acceptances and no
unchanged refactor outputs under the whitespace-normalized identity check.

On the **four tasks common to every arm** (eight trials per arm):

| Arm | Hidden successes | Proposals | Input tokens | Output | Reasoning |
| --- | ---: | ---: | ---: | ---: | ---: |
| Rust + examples | 8/8 | 8 | 10,322 | 256 | 155 |
| gilt + proof | 8/8 | 10 | 13,666 | 325 | 303 |
| Verus + proof | 8/8 | 10 | 14,924 | 382 | 502 |

Cache read/write counts were zero. Keep token components separate; these are not
provider billing figures. Proof-lang used **32.4% more input tokens than Rust** and
**8.4% fewer than Verus** on common tasks. Those small-sample observations are not
evidence of a general advantage. On all six tasks, Rust and Verus each passed
12/12 trials; gilt supported only 4/6 tasks and passed its 8 supported trials.
Do not compare full-arm token totals as though they covered equal work.

Median controller wall times on common tasks (including transport and grading)
were 4.88 s Rust, 5.10 s gilt, and 9.21 s Verus. These are workflow timings,
not generated-program runtime benchmarks or controlled latency estimates.

### What caused retries?

- Both gilt fee refactors first proposed an unavailable `min` function.
- One Verus fee refactor used unsupported `std::cmp::min`.
- One Verus midpoint proposal added a proof assertion that its chosen tactic
  failed to establish; the revised proof passed.

Thus retries predominantly measure API/documentation and proof-expression friction,
not successful repair of deeper behavioral bugs. Most tasks still exhibit a ceiling
effect. Future comparisons need accurate API inventories in every arm and harder,
independently authored tasks before freezing the larger effectiveness suite.

### Evidence and preliminary decision

`evidence/calibration-v1/` retains all prompts, responses, token fields, sources,
compiler/verifier reports, hidden executions, dependency/source hashes and the
exact hidden corpus. `scripts/audit_calibration.py` reconstructed all successful
hidden outputs and usage totals, checked source/response hashes, verified the 16
supported reference cells and rejected mutations, and found no unchanged refactors.
The 11 defective seed cells were rejected; the five correct refactor seeds passed.
Reference preflight took 13.60 seconds, excluding authoring and installation work.

**No productivity win for a new language is established.** For the next application
experiment, prefer Verus as the foundation candidate: it covered tuple state and
unbounded-length batches while supplying source proofs. Retain gilt as an
experimental frontend rather than expanding it to production scope on this evidence.
This is a direction for further testing, not proof that Verus wins on real projects.

This is a new calibration suite, separate from the three-task token-formatting
pilots and from the proposed 30-task effectiveness study. The protocol is
`benchmarks/calibration/PROTOCOL.md`; host-owned definitions and reference bodies
are in `scripts/calibration_tasks.py`.

## Task surface

1. **Midpoint repair:** floor-average full-width unsigned endpoints without
   overflowing the intermediate sum.
2. **Rounded-fee feature:** round up a one-per-thousand fee and apply a cap,
   including zero and maximum-width boundaries.
3. **Revocation repair:** revocation and frozen state override both owner and
   delegated authorization, while insufficient funds preserve balance.
4. **Fee composition refactor:** preserve joint accounting after a peer switches
   to a fee-inclusive debit; simplify the already-correct recipient policy.
5. **Retry receipt refactor:** atomically return balance and sequence state;
   duplicate/old sequence numbers and denied requests change neither component.
6. **Batch admission feature:** check a variable-length batch's mathematical sum
   against available funds without overflow or partial application.

Tasks 5 and 6 are unsupported by gilt's current tuple/vector/loop feature
set. They stay in the denominator. Rust and Verus references exist for all six;
gilt references exist for four. No durable filesystem theorem is implied by
the in-memory receipt and batch tasks.

## Fairness and assurance boundaries

Every arm receives the same natural-language requirement, mathematical contract
and public examples. Syntax and feedback necessarily differ. Models propose only
the candidate body. References and the Python BigInt behavioral oracle remain
host-only. Rust receives executable example feedback; Verus and gilt must
also pass their fixed contracts. All final candidates run the same deterministic
boundary/randomized hidden corpus for that task.

Boundary/random testing is not universal verification. Verus contracts are checked
over the source semantics; compilation is not independently proved here. Proof-
lang results are interpreted and Verus/Rust results are compiled, so runtime and
setup measurements are workflow comparisons rather than identical backends.

Verus proof escape hatches, attributes, unsafe code, declarations and string
literals are excluded from the proposal surface. Compilation and candidate
execution run inside bubblewrap with separate user/PID/network namespaces, a
temporary workspace, read-only toolchains, and no host home/repository. Startup
probes check hidden-file isolation, read-only toolchains, network isolation and
timeout enforcement. Process CPU/address-space/output limits are applied. This
assumes a trustworthy host kernel and bubblewrap; it is not a formal sandbox proof.

## Reproduction

Install the Linux Verus archive and Rust toolchain pinned in
`tools/calibration-dependencies.json`; verify the published archive SHA-256 before
extracting. The release includes its solver. Install bubblewrap with unprivileged
user namespaces available. Keep the downloaded verifier outside the repository.

```sh
rustup toolchain install 1.98.1-x86_64-unknown-linux-gnu --profile minimal
cargo build --locked --release
cargo build --locked --release --example calibration_eval
python3 -m unittest discover -s scripts -p 'test_*.py'

GILT_Z3=/path/to/z3 python3 scripts/calibration.py \
  --verus /path/to/verus-x86-linux \
  --toolchain "$HOME/.rustup/toolchains/1.98.1-x86_64-unknown-linux-gnu" \
  --out /path/to/new-evidence-directory
```

Without `--trials`, this validates references, seeded implementations and rejected
mutations, and probes the sandbox. Add `--trials` to run the fixed two-repetition
calibration using the measured OpenCode session transport. Model credentials are
managed by OpenCode; they never enter the candidate sandbox. Each proposal uses a
fresh one-step session with tools denied and usage required.

The output records public suite definitions, tool versions, source-script hashes,
reference validation time, full compiler/verifier diagnostics, candidate sources,
model prompts/answers/usage, and final hidden grades. No controlled human-hours
setup measurement is claimed. Future effectiveness work must account for that
cost rather than treating this fixture as free.

These tasks and references were prepared by the same assistant/model family used
for the trial solver. Fresh sessions prevent direct context sharing, but this is
not an independently human-authored benchmark and task-selection bias remains.
Refactors begin behaviorally correct: separately audit whether their output
actually changed, rather than counting an unchanged program as a successful
requested refactor. No claim about human code quality follows from hidden tests.
