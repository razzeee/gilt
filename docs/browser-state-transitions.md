# Verified browser state transitions

With Node.js and Z3 on `PATH`, run `scripts/dev build stage` once. Run
`python3 scripts/browser_search_demo.py` from the repository root.
Open `target/browser-state/prototype.html` directly. It includes all
generated code and needs no server. Use `--out NEW_DIRECTORY` for another build.

## Design

The next browser slice adds **flat immutable records**, lowered to scalar output
projections and a relational postcondition. The existing solver backend already
knows how to check every component's arithmetic; a generated witness additionally
proves that those actual components jointly satisfy the source contract. JavaScript
constructs one frozen result object from those same checked components.

The protected baseline includes record layouts, source signatures, the relational
postcondition formula and witness contracts. Merely protecting an `ensures true`
witness while leaving its formula in an editable body would be unsound; the formula
is itself protected by a helper's exact equivalence contract. Changing a component
body is allowed but causes full-program reverification. This is whole-program
verification: uncontracted projection functions are not modular proof interfaces.

Record functions have scalar/flat-record parameters and a flat-record result.
Bodies return an object literal of scalar expressions and may now use
[checked scalar const bindings](checked-browser-bindings.md) and record shorthand.
Records have 1–16 fields;
nested records, aliasing, mutation, loops, record function calls and arbitrary
TypeScript are out of scope. Source expressions cannot name compiler-generated
identifiers. Record inputs are snapshotted field-by-field once before computing
projections, and scalar values are domain-checked. This is a value snapshot, not a
claim about atomic reads of adversarial JavaScript proxies. Outputs are frozen.

Postcondition helpers execute as checked booleans as well as participating in the
proof; their arithmetic must therefore be safe under the declared precondition.
This bounded implementation does not yet support all mathematical-integer formulas
that the underlying scalar specification language can express.

## Search lifecycle

Source: `examples/browser-search/transitions.vts`.

- State: `epoch: u64`, `active: boolean`.
- Start: when epoch is below MAX, increment and activate, with `accepted: true`.
  At MAX, preserve the entire state and return `accepted: false`. No wraparound.
- Cancel: retain epoch and set active to false.
- Finish (success or error): accept exactly when active and ticket equals epoch.
  Preserve epoch; close activity on acceptance. A stale finish preserves activity.
  Repeated finishes cannot be accepted without a fresh start.

The adapter now replaces its lifecycle state with the generated transition result.
It no longer separately computes epoch increments, cancellation or closure rules.
Query/result payloads, promise callbacks and DOM operations remain ordinary JS.
There is no `await` between transition evaluation and state/payload publication.
The initial inactive epoch-zero state is constructed by the adapter. Tickets are
captured from accepted starts and are not forged by external callers.

## Assurance boundaries

The source transition contracts are proved for all admitted scalar field values.
Long-running freshness follows from strict increment on accepted starts, no ticket
reuse at exhaustion, and checking equality/activity on every finish. Arbitrary
browser schedules and adapter ownership are tested rather than formally modeled;
the adapter must not bypass the generated transition decisions. JavaScript code
generation, object snapshot/assembly, Z3 and the underlying proof toolchain remain
trusted. This is still a demonstration integration, not a deployed production app.

The original scalar example and its baseline remain as compatibility fixtures.
The demo builder uses a new record-contract baseline, never silently upgrades one.
Formatting, LSP, source maps and `.vts` edit chunks remain future work.

## Verified delivery evidence

- `evidence/browser-state-v1/proof.json`: all 14 lowered functions proved with
  28 solver queries. This includes the component functions, protected relational
  helpers and their joint-result witnesses.
- `tests/web_records.rs` additionally proves four compositions over full-width
  inputs: old tickets rejected after start, no completion after cancel, no duplicate
  acceptance, and acceptance of the new ticket immediately after a successful start.
- Four body mutants (ineffective cancel, stale acceptance, stale finish cancelling
  current work, epoch wraparound) reach the proof gate and fail with counterexamples.
  Weakening a source contract fails baseline comparison. Valid body refactoring
  preserves the baseline. Existing artifacts cannot be overwritten.
- Full Rust suite including Z3, native and Node checks: **64 passed**. Clippy
  `--all-targets -- -D warnings` passed.
- The generated ES module passes full-width/invalid-input tests, frozen-result and
  single-read getter checks, six completion orders, cancellation, stale errors,
  current errors and invalid-payload handling using the actual controller.
- Chromium opened the self-contained artifact directly. The race displayed only
  Browser results at epoch 2, ignored ticket 1 and closed activity. Cancellation at
  epoch 3 kept results empty and ignored ticket 3.
- T3's separate headless HTML preview service still timed out; direct Chromium
  interaction checks passed and the self-contained page was published inline.
- `evidence/browser-state-v1/manifest.json` binds retained source snapshots and
  generated artifacts to hashes. `prototype.html` is the runnable demonstration.

This closes the bounded state-transition implementation goal. It does not close
the larger language goal: collections, composable record APIs, application-scale
proof cost, editor integration and production adoption remain unestablished.
