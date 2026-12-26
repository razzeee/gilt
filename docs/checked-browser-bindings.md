# Checked local bindings: removing measured agent verbosity

The browser-value pilot failed its output-cost gate. Drain/retry proposals in
ordinary TypeScript used local variables; the verified dialect forced repeated
conditions. This implementation addresses that observed limitation while retaining
the original failed result in `docs/browser-agent-value-results.md`.

## Supported form

Record functions may now declare up to 16 immutable scalar bindings before their
return object. Types are inferred, or explicitly `boolean`, `u8` or `u64`. Literal
integer bindings default to u64; annotate u8 when that width is required.

```ts
const published = state.active && ticket === state.epoch;
const restarted = published && state.queued && state.epoch < 18446744073709551615n;
return {
    epoch: restarted ? state.epoch + 1n : state.epoch,
    active: published ? restarted : state.active,
    queued: published ? false : state.queued,
    published,
    restarted
};
```

Record shorthand is accepted. Bindings may refer to parameters and earlier scalar
bindings. Shadowing, forward/self references, mutable bindings, reassignment and
record aliases are rejected. Public contract clauses cannot depend on implementation
locals. The rest of the bounded record-language limitations remain unchanged.

## Safety and baseline preservation

Every initializer becomes a checked scalar helper under the original precondition,
including initializers whose values are unused. This matters: merely substituting
an initializer into a guarded output would incorrectly hide an overflow that occurs
eagerly in the source. Tests reject both unused overflow and an unsafe initializer
guarded only at its later use.

Compiler-created local helpers are implementation details, excluded from the
protected public snapshot. The original signatures, record schemas, relational
postconditions and output witnesses stay protected. After that comparison succeeds,
the **entire** generated program, including every helper, is verified. This does not
turn unchecked helper bodies into assumptions. Adding or renaming a local does not
require approving a contract change.

JavaScript snapshots record inputs once, eagerly calls initializers, and returns a
frozen result. Pure projection helpers may recompute binding expressions; this is
semantically equivalent for the scalar, effect-free subset but is not an optimized
runtime strategy for large programs.

## Engineering evidence

`python3 scripts/replay_browser_bindings.py --out NEW_DIRECTORY` takes the four
existing TypeScript drain/retry responses from the frozen pilot, unchanged, and
checks them under the same original verified contracts and behavioral corpora.
All four now prove and execute correctly. Eight controls (unsafe unused initializers
and incorrect shared conditions) fail with proof counterexamples. Artifacts:
`evidence/checked-bindings-replay-v1/`.

The complete Rust suite now has **67 passing tests**, including Z3/native/Node
checks. Clippy with warnings denied also passes. Existing no-local baselines and
browser integration tests remain compatible.

This proves that those concise agent-written bodies can receive the extra source
assurance without expansion. It is reused-proposal engineering evidence, **not**
fresh model-cost evidence or a retroactive pass for the failed pilot. The goal's
next phase is one prospective comparison on new untrialed tasks with the original
thresholds retained.
