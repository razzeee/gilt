# Valen and Mojo on Aileron collection and transaction policies

Mojo 1.2.0 passed all 18 first attempts. Valen with C-backed lists passed
8/18 first attempts and 14/18 after one repair. All ten initial Valen
rejections were compiler diagnostics. No executable submission in this
extension disagreed with the public or withheld oracle.

| Arm | Collections: first / final (of 16) | History: first / final (of 2) | History input / output tokens including repairs |
|---|---:|---:|---:|
| Rust | 15 / 15 | 2 / 2 | 5,928 / 885 |
| Roc RC1 | 14 / 16 | 2 / 2 | 6,010 / 931 |
| Rust + Verus | 14 / 14 | 2 / 2 | 6,596 / 1,127 |
| Mojo | 16 / 16 | 2 / 2 | 6,014 / 764 |
| Valen with C-backed lists | 8 / 13 | 0 / 1 | 13,858 / 1,973 |

Rust, Roc and Verus **collection** scores are from the earlier timed run. The
three timed-out Rust/Verus original bodies all passed a later diagnostic recheck.
Both **history** Verus submissions proved the supplied prefix specification.
The history costs cover model responses only, including repair prompts. The
eight Mojo collections used 30,250 input / 1,819 output tokens, the adapted
Valen collections 51,096 / 3,497 including repairs. No production integration,
toolchain provisioning, reference preparation, or contract-authoring effort is
included in those totals.

## What actually failed

The Valen batch, quota, resume, and round tasks repeatedly hit the same issue:
`i64(0)` passes an integer value to a conversion expecting a borrow; `0i64`
works. Both closed-round repairs initialized a mutable cursor with `j = start`,
inferred a reference, then tried to assign an integer to it. One history repair
computed the right snapshot expression but passed the temporary directly to
`i64`. The other history repair passed. In a separate diagnostic, one local
type correction to each of the four unaccepted final proposals made all four
pass both corpora. Those edits were not agent repairs and do not count as wins.
The Valen prompt demonstrated `i64(i)` on a variable but did not show a literal
or temporary conversion. This measures tool-denied one-shot language use with
that prompt, not developer performance with tools and language documentation.

## What was compared

The new history policy folds a complete trace, returning a state and status
snapshot after each command. A public trace rejects an oversized continuation,
accepts a reversed-order retry once, rejects its replay, cancels, remembers new
IDs, rejects a stale completion, and then accepts the new round's continuation.
The 20 public histories contain 461 events; the 64 withheld histories contain
2,131. The model uses a four-value wrapping epoch, two pending ID slots, and a
six-unit capacity; it is a benchmark, not the production daemon. All five arms
used the same examples, oracle and case sets. Only Verus was given an additional
formal specification and required to prove it. Finite tests for the other arms
do not establish the same guarantee.

The native Valen control is a separate outcome. At compiler commit
`b2aa19bdcd01570efba6684fac9a3d08a43c7d37`, we needed to move C++ type
definitions ahead of their first by-value use and pin an older Rust nightly to
build the upstream container. A scalar program returned 42. A program that
allocates a native three-element array, appends one word, and reads it back
aborted in the compiler's `incrementRSASize` assertion before execution.
Neither build issues nor the array control were counted as agent failures.

The measured Valen adapter preserves every u64 bit pattern using i64 words,
exposes checked list reads and output append/clear, and provides unsigned
remainder for decoding trace words. C owns the buffers; Valen implements the
prefix count, matching, state changes, and decision logic. This exercises the
same behavioral workload but does not measure native collection ownership,
allocation or borrowing costs.

The extension used two fresh `gpt-6.2-astra/medium` sessions per task and arm,
with at most one repair after public rejection. Before each arm ran, all
references passed both corpora and all empty-output mutants failed both.
The 42 first proposals and ten repairs are in `evidence/aileron-valen-mojo`,
alongside the frozen schedules, compiler controls and post-hoc diagnostics.
