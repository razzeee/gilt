# Contract-based modular verification

Use `--modular` on `prove`, `baseline`, `chunk`, or `merge`. Inline verification
remains the default and serves as a concrete reference implementation.

```sh
gilt prove examples/transfer.proof --modular \
  --baseline examples/transfer.contracts.json --json
```

## Acceptance rules

1. Type check the complete source and reject recursive body/contract dependencies.
2. Verify callees before callers in dependency order. A failed or inconclusive
   callee blocks its callers; a cached caller result does not bypass that gate.
3. Represent calls by deterministic uninterpreted functions of their arguments.
   Check argument ranges, expression safety, and call preconditions at each use.
4. Constrain an abstract return by the callee's already-proved postconditions and
   result range, guarded by argument/precondition validity. No callee body is
   expanded into the caller's safety/postcondition query.
5. Prove non-vacuity with a separate **concrete** precondition query. Existential
   abstract return values must not invent inputs that the real function rejects.
6. Accept only when real admitted inputs exist and the abstract violation query
   is unsatisfiable. Run executable tests as well.

The semantics are pure and acyclic. Each guarded contract instance holds for the
actual already-verified function, including hypothetical valid calls in branches
that do not execute. The abstract functions therefore include the concrete
implementation as one model. Unsatisfiability over this larger set of behaviors
establishes the property for the implementation too. This reasoning still trusts
the translation and Z3; it is not an independently checked metatheorem.

## Weak contracts and counterexamples

A satisfiable abstract violation may describe behavior permitted by a weak
contract but never produced by the actual implementation. The verifier runs a
concrete violation query to classify it:

- Concrete `sat`: retrieve and replay an actual input, reporting the real failure.
- Concrete `unsat`: report `contract-insufficient`, with an inconclusive function
  status and a failing command. Do not silently fall back to acceptance.
- Concrete `unknown` or a tool failure: remain inconclusive and fail closed.

For example, two callees each guaranteeing only `result <= 1` do not let a caller
prove that their sum is at most one, even if both currently return zero. Stronger
published contracts are needed. This prevents callers from silently relying on
implementation details during isolated refactors.

## Query reuse across chunks

Changing a verified callee body without changing its contract leaves the callers'
modular safety queries unchanged. The current run still re-establishes the callee
proof before reusing caller answers. Tests, static validation and baseline checks
always execute. Concrete non-vacuity queries may change when preconditions call
the refactored function; those queries must be re-solved.

`proof_mode`, dependency lists, and `concrete_counterexample_query` make the proof
method and counterexample classification explicit in JSON. Stored artifacts remain
untrusted inputs. Modular chunk merge re-proves the full composed program using
these dependency rules.

## Observed verification and benchmark

Both existing transfer and recovery policies pass in modular mode. Adversarial
tests cover false/vacuous callee contracts, invalid preconditions, unreachable
invalid calls, deterministic repeated calls, weak contracts, dependency ordering,
and cache invalidation. An exact-contract arithmetic call corpus is checked against
concrete inline verification.

The saved nine-function synthetic call DAG benchmark uses `u64` inputs and exact
identity contracts. Over three release-build runs:

- Inline queries totaled **1,533,580 bytes**, median process time **428.22 ms**.
- Modular queries totaled **22,355 bytes**, median process time **252.39 ms**.
- Both modes issued 18 solver queries and all 36 saved queries replayed with their
  expected `sat`/`unsat` results.
- Refactoring the leaf body left all eight callers' modular violation queries
  byte-identical.

This is a constructed call-DAG result, not a general performance claim. Run
`scripts/modular_benchmark.py` to reproduce it. Exact sources, queries, timings and
results are in `evidence/modular-benchmark/`; the modular transfer proof is in
`evidence/modular-transfer/`.
