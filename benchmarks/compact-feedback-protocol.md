# Compact-feedback engineering pilot (recorded before running)

The measured full-report pilot used 17,464 proof-arm input tokens versus 12,262
example-arm input tokens. Both arms repaired 6/6 tasks in one proposal. Test the
specific engineering hypothesis that report provenance and successful-obligation
metadata can be removed from model feedback without removing useful diagnostics.

Run the same three tasks, two repetitions, fixed model, three-proposal cap and
90-second timeout through the same measured-session transport, using compact
feedback in both arms. Retain all diagnostic messages and counterexamples and
names/status of failed or inconclusive functions. Store complete host reports.

Target: at least 20% lower proof-arm **input** tokens than the recorded full-report
pilot, with all six proof trials still passing hidden evaluation. Report other
token components and example-arm results too. No reruns or dropped cases based on
outcome. Missing usage or infrastructure failure invalidates an aggregate claim.

This is a sequential engineering comparison with small samples, not seed-matched
or randomized across report formats. It cannot establish general productivity or
an advantage over Rust. Cache/input components are reported separately. The
original harder-task comparative protocol remains open regardless of this result.
