# Browser policy slice: TypeScript-shaped source to checked JavaScript

Historical first slice. The demo builder now uses the subsequent
[verified record transitions](browser-state-transitions.md); the scalar source and
baseline below remain supported compatibility examples.

This is the first executable probe of the browser-language direction, not a
general TypeScript implementation or a productivity result. It reuses gilt's
existing solver backend rather than Verus. The browser actually calls generated
policy code; the proof is not of a parallel, unused model.

## Run

Use Python 3, Node.js and Z3. Set `GILT_Z3` to the Z3 executable if it is
outside `PATH`. Build a standalone stage once in a new directory:

```sh
scripts/dev build stage
python3 scripts/browser_search_demo.py
# Open target/browser-state/prototype.html directly in a browser.
```

The output directory must be new. The resulting HTML is self-contained, uses no
CDN or external network, and includes the compiled policy and ordinary JS adapter.
The catalogue is local and latency is simulated; this is not an owner-selected
production frontend integration.

The CLI is also usable separately:

```sh
scripts/gilt-web build examples/browser-search/policy.vts \
  examples/browser-search/policy.contracts.json new-policy.mjs
```

`scripts/gilt-web` lowers the browser dialect to gilt. It runs `stage/gilt-driver`
for proof and JavaScript generation. To select a different stage, export
`GILT_DRIVER` with the absolute path to its `gilt-driver`. A missing stage
stops the build.

`scripts/gilt-web baseline SOURCE` verifies a proposed initial source and prints a contract
snapshot for review. Normal builds require that snapshot and never update it.
Protect its provenance in the caller/CI, as with existing gilt baselines.

## What works

The `.vts` dialect supports exported pure functions, `u8`/`u64` and `boolean`,
BigInt literals, expression returns, ternaries, arithmetic/comparisons, short-circuit
booleans and acyclic function calls. `requires(...)` and `ensures(...)` declarations
inside the function are compiler syntax, not runtime TypeScript library calls.

```ts
export function canPublish(current: u64, ticket: u64, active: boolean): boolean {
    ensures(result === (active && current === ticket));
    return active && current === ticket;
}
```

Compilation validates and lowers to the existing proof AST, checks the exact
contract baseline, proves the complete lowered program with Z3, and only then
publishes a new ES module. A failed proof does not publish output. Existing output
files cannot be overwritten; publication uses a same-directory temporary file and
no-clobber persistence. This is atomic artifact publication, not an implemented
multi-edit/browser deployment transaction. The existing chunk tooling still operates
on `.gilt` sources; `.vts` chunks are not implemented.

JavaScript callers pass and receive `number` for `u8` and `bigint` for `u64`.
Boundary checks reject fractions, wrong types and out-of-range values. Requires and
ensures checks also remain in emitted code. No floating point or implicit coercion
is allowed. Division/remainder are rejected pending matching specification-integer
rounding semantics. Runtime checks do not replace the proof gate.

## Exact guarantee and boundaries

`nextEpoch` proves strict increment for every admitted u64 input. Its precondition
excludes the maximum; the emitted boundary check fails closed instead of wrapping.
`canPublish` proves the exact active-and-equal-epoch rule for every pair of u64 values
and both booleans. These are scalar source-level proofs, trusting the existing
frontend/type checker, symbolic encoding and Z3.

The ordinary JavaScript controller owns epoch/activity state, captures tickets before
awaiting, and invokes the checked policy immediately before synchronous publication.
Cancel closes publication. Start advances the epoch and reopens it. The controller,
DOM, event loop, compiler emission and HTML bundling are trusted/tested boundaries;
the complete asynchronous state machine is **not** formally proved. Neither aborting
network traffic nor crash/reload persistence is required by this model.

Tests cover full-width boundaries, invalid JS arguments, all six completion orders
of three requests, cancel/restart and stale rejection. Compiler tests reject seeded
wrong policies and contract weakening, preserve existing artifacts, and check emitted
branch/call behavior across all u8 inputs and both boolean choices. Existing toolchain
tests also run, including solver/native tests. The HTML is a throwaway interaction
shell, not a production frontend.

## What this answers—and what remains

We can already emit browser-executable policy code from familiar-looking syntax
without losing the existing scalar proof and protected-contract checks. This is a
small technical feasibility result, not proof that verification will remain cheap
for application-scale code.

Still absent: records, collections, loops, effects/async semantics, arbitrary TS/npm
interop, declarations/source maps, and `.vts` formatting/lint/LSP/chunk support.
Existing `.gilt` tooling does not automatically cover the new dialect. No agent
cost comparison or prospectively timed authoring total was collected here.

The most informative next language capability is a typed state/reducer representation
that moves the adapter's epoch/activity updates into the verified core. That would
strengthen the guarantee beyond this predicate while keeping DOM/network effects
explicit. A production integration and tooling are separate subsequent work.

## Validation in this implementation

- Full Rust suite, including ignored solver/native tests: **60 passed**.
- Clippy with `--all-targets -- -D warnings`: passed.
- Standalone generated HTML opened in Chromium via `file://`; the old/new race
  displayed only the two Browser results and logged rejection of ticket 1.
- The start/cancel interaction kept results empty and logged rejection of ticket 3.
- T3's separate HTML preview service timed out twice; the Chromium interaction
  checks above succeeded independently.
