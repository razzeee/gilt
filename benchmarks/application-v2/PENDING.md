# Pending extension: local schema and transition rules

This extends `SEMANTICS.md`; it remains an assistant-authored subset and is not
an upstream compatibility claim or a frozen measured task suite.

## State and schema

Accounts keep the posted `u128` debit/credit counters from the baseline. The
immutable request history records `{id, kind, pending_id, transfer}`. `kind` is
0 ordinary, 1 pending creation, 2 post, or 3 void. `transfer` contains the same
positional debit/credit indices, ledger and amount as the ordinary kernel.

A separate status vector aligns with history: ordinary/resolution records have
status 1; pending creations have status 0 (active), 2 (posted), or 3 (voided).
Resolving a pending transfer changes only this metadata and appends a new immutable
resolution request; it never overwrites the original request.

Outgoing/incoming pending totals are mathematical sums over active creations for
each account. The implementation computes them from history, not a mutable cache.
For every account: outgoing pending <= posted credits - posted debits, and
incoming pending <= MAX - posted credits. Incoming pending cannot fund outgoing
transfers. Conserved funds remain the mathematical sum of posted credit-debit
balances; pending totals reserve capacity but do not move posted funds.

## Admission and error precedence

1. Zero request identity: 11.
2. Existing identity: compare kind (14), pending_id (15), debit (7), credit (8),
   ledger (9), amount (10); exact raw-payload replay is 6 and changes no state.
3. Unknown kind: 16.
4. Ordinary/pending creation must use pending_id zero (otherwise 22), then the
   baseline endpoint/ledger checks 1–3. Available funds subtract active outgoing
   reservations (4); credit capacity subtracts active incoming reservations (5).
5. Post/void must reference an existing history identity (17), which must be a
   pending creation (18) and still active (19). Resolution debit/credit/ledger
   fields must all be zero, meaning inherited endpoints (otherwise 21).
6. Posting amount MAX means the full reservation; another amount must be <= the
   reservation (otherwise 20). Posting zero releases everything without moving
   funds. Void requires amount zero (otherwise 20).

**Local deviations:** only canonical zero/inherited endpoint fields are accepted
on resolution; matching nonzero supplied fields are not supported. Retry equality
compares raw payloads, so MAX versus an equivalent explicit amount conflicts for
the same resolution ID. Failed identities are not retained. Error codes and their
precedence are this pilot's API, not upstream numeric result values.

## Successful transitions

- Ordinary: post the amount and append a status-1 request.
- Pending: append a status-0 request; posted counters do not change.
- Post: remove the full reservation from active totals by marking its status 2;
  post only the requested normalized amount; append a status-1 resolution.
- Void: mark the pending creation status 3 and append a status-1 resolution;
  posted counters do not change.

Every failure/replay preserves all accounts, history and status metadata. A
different resolution identity cannot post or void an already resolved creation.
An exact retry of the original resolution still returns exists because identity
lookup precedes current terminal-state checking.

Chain integration must include status metadata in tentative copying and rollback.
The existing chain boundary and code-attribution policy stays unchanged. Expiry,
fees, balancing transfers, durable I/O and concurrency are excluded.
