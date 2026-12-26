# Application pilot v2: selected local semantics

This freezes **implementation semantics**, not an independent evaluation suite.
It builds on `kernel-scope.md` and the pinned primary sources in
`docs/application-task-sources.md`. It is an assistant-selected, deliberately
limited model, not a TigerBeetle compatibility implementation.

## Ordinary transfer identities and history

- Accounts retain the baseline positional identities, `u32` ledger, `u128`
  posted counters, and uniform `debits <= credits` invariant.
- Every request adds a nonzero `u128` transfer identity. Zero yields code 11.
  Other identity values, including the maximum, are accepted locally; upstream
  identifier restrictions are not implied.
- Identity lookup precedes new-transfer endpoint, ledger and balance validation.
  An existing identity compares debit index, credit index, ledger, then amount,
  in that order. Conflicts yield codes 7, 8, 9, 10 respectively. Exact replay
  yields code 6 (`exists`) and changes no state.
- A new successful transfer yields code 0 and appends its complete immutable
  request to history. History identity values are unique. New unsuccessful
  transfers use baseline codes 1–5 and leave accounts and history unchanged.
- **Local deviation:** failed identities are not retained. Retrying a rejected
  new transfer after balances change may succeed. Upstream's remembered transient
  failure behavior is excluded. Historical balance receipts are also excluded;
  ordinary exact retries return `exists`, not a historical state snapshot.
- History and account counters are separate observable state; grading compares
  both. Conservation alone does not establish correct identity handling.

## Linked chains

- A boolean `linked` belongs to the batch envelope, not persistent request
  identity. A true flag joins the event to the next event; the first false flag
  closes the chain. Multiple chains in one batch are independent.
- Each closed chain executes in order on tentative state. Codes 0 and 6 both
  count as success locally: an exact replay is a successful no-op inside a chain.
  Other codes fail the chain at the first failing event.
- On failure, discard **both** tentative account and history changes. The first
  failing event receives its own code; every other event in that chain receives
  code 12 (`linked_event_failed`). Later independent chains continue from the
  last committed state.
- A trailing open chain is not executed. Its final event gets code 13
  (`linked_event_chain_open`), and preceding events in that chain get code 12.
  This precedence over hypothetical validation failures in the unexecuted chain
  is a local explicit choice.
- Financial ordering and chain boundaries follow the pinned linked-events
  requirements. Treating `exists` as success and rolling back all local history
  metadata are explicit subset choices, not claims of full upstream behavior.

## Pending-resolution extension target

The next extension will add pending debit/credit counters, immutable creation and
resolution history, and explicit reservation status. Reservation admission counts
outgoing pending amounts against available posted credits; incoming pending
credits cannot fund another transfer. Posting part of a reservation consumes the
posted amount and releases the entire remaining reservation; voiding releases it
without posting. A reservation resolves at most once. Full posting uses either
the reserved amount or `u128::MAX`, not the historical zero-as-full convention.

Pending operations will require a separately recorded extension of the request
schema, conflict precedence, counter overflow checks and error codes before their
implementation or grading. This target paragraph does not claim those details
are implemented or fully specified. Expiry, logical clocks and automatic expiry
are excluded initially.

## Representation and proof boundary

The ordinary application owns an account vector and immutable request-history
vector. Pure transitions consume and return the state; lookup reads history.
Verus contracts specify exact results, accepted field deltas, history append,
unchanged failures/replays, unique identities, and balance conservation. Chains
must add ordered-transition and rollback contracts, not merely final conservation.

The Rust arm exposes the same structs and functions. Both native drivers use the
same wire format and common mathematical-integer trace oracle; each full snapshot
includes history. The existing baseline remains a module with its original
contracts, rather than rewriting frozen accounts-kernel-v1 sources.

Serialized invocation, valid initial account counters, allocation success and
honest host parsing are assumptions. Persistence, concurrent scheduling, durable
client identities and compiler correctness remain outside these source proofs.
