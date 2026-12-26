# Roc, Rust and Verus on Aileron's tool-turn decisions

**Keep Rust as the default. Use Verus selectively for protected invariants.
This benchmark did not identify a reason to introduce Roc into Aileron.**

The workload extracts the decision rules of [`ToolConversation::remember` and
`complete`](https://github.com/razzeee/aileron/blob/5b7bc6d099438f24bbb1dfd2454752de024fe1cb/crates/aileron-daemon/src/tool_conversations.rs).
Stale completions must not clear another turn. Remembering a batch additionally
checks call count, IDs and context limits in priority order. Test the decisions,
not a copy of the JSON machinery: ID uniqueness/history and size validation are
represented by two host-supplied flags. No daemon checkout was changed.

## Observed agent work

Two tasks, two repetitions each, per language. Twelve distinct tool-denied
gpt-6.2-astra/medium sessions, one proposal each, with complete recorded usage.
All twelve generated expressions compiled and passed 288 Rust-host cases each.
References first passed the same host; one wrong implementation per task/arm was
rejected by the behavioral tests (Rust/Roc) or during proof (Verus).

| Arm | First-shot correct | Input | Output | Reasoning | Median model request | Median build + link + behavioral cases |
|---|---:|---:|---:|---:|---:|---:|
| Rust | 4/4 | 5,782 | 156 | 26 | 4.53 s | 94 ms |
| Roc | 4/4 | 5,948 | 160 | 24 | 4.53 s | 300 ms |
| Verus | 4/4 | 6,126 | 158 | 34 | 4.46 s | 699 ms |

The last column includes proof for Verus and a native archive build for Roc.
It is **not request-processing latency in Aileron**. Totals include common session
overhead; reasoning tokens are reported separately. The Roc cost criterion was
fewer input and output tokens than Rust with no correctness loss. It failed:
Roc used 2.9% more input and four more output tokens across all four proposals.
That difference is too small and the task set too narrow to rank agent ease.
Against Verus, Roc saved 178 input tokens but used two more output tokens.

## Integration and assurance

- **Rust:** direct function call from the shared Rust driver; no extra ABI.
- **Roc RC1:** not just a `roc test`. Built `libdecision.a` for `x64glibc` and
  linked it into the Rust driver. The scalar ABI required a 12-line Roc platform,
  five lines of Rust extern/wrapper code and a Roc app header. This exercises
  argument order, flags, full-width integers and result codes. It does not price
  marshalling variable-length tool IDs or deploying the archive across targets.
- **Verus 0.2026.10.04.426d8b0 / Rust 1.98.1:** same Rust call shape. Supplied
  five postcondition clauses for `remember` and one for `complete`. All four
  accepted proposals reported `1 verified, 0 errors` before native tests. The
  proof covers the decision for every admitted input, not whether the daemon
  obtained the right flags or applied the returned decision. The agent did not
  write those contracts. One development preflight required a specification
  rewrite because of ambiguous integer literals.

This deliberately small body-edit comparison measures marginal proposal effort,
not elapsed human effort to design the glue or contracts. It excludes lists,
tag-union design, JSON, concurrency, rollover policy and real integration into
daemon call sites. Both repetitions often produced identical bodies; there was
no repair opportunity. No language demonstrated fewer observed bugs. For a
decision about replacing more of the daemon, the discriminating workload would
be `continue_with` over actual variable-length call/result IDs, including Rust
ownership at the Roc boundary and proof-authoring effort in Verus.

## Reproduction

Protocol and platform: `benchmarks/aileron-roc/`. Runner: `scripts/aileron_roc_bench.py`.
Run first without, then with `--trials`, supplying `--roc`, `--rustc`, `--verus`
and a fresh `--out` path. The measured run is `evidence/aileron-roc-v3/`, including
frozen source hashes, preflight, prompts, responses, transport and graded results.
Earlier preflight-only directories retain the Roc unused-parameter warning and
Verus inference diagnostics; neither received model trials. Roc RC1 returned 2
for warnings-only builds even while producing a valid archive. The harness
requires its explicit zero-error build message and artifact before linking.
