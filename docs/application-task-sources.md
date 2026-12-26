# Application-change task sources: TigerBeetle

## Status and provenance

These are **externally authored application requirements, selected and adapted by this assistant**, not independently authored benchmark tasks. The prior four-task tiny-ledger experiment's first-proposal ceiling and lack of productivity advantage motivate investigating harder changes; these candidates do not establish difficulty or a productivity benefit. No implementation, task solutions, or model trials accompany this note.

Primary sources were retrieved from the official `tigerbeetle/tigerbeetle` repository on **2026-10-17 UTC** (retrieval clock observed at `2026-10-17T01:10:35.578867+00:00`). `git ls-remote ... HEAD` returned **`0450c32b2c3c3ab6114f3402cc601341cc8192aa`**; raw files were fetched at that exact revision. This is an observed revision, not a claimed release or commit date. Links below pin it. Current behavior is distinguished from the historical client-version notes in those files.

**Independent review of selection, adaptation, acceptance criteria, and difficulty is still required before freezing a 30-task study.** TigerBeetle's authors did not author or endorse this benchmark. Public upstream code is an implementation reference and possible model-training exposure, not a hidden oracle or evidence of independent task authorship.

## Primary evidence index

| Source | Evidence at the retrieved revision |
| --- | --- |
| [S1: Multi-debit/credit recipe](https://github.com/tigerbeetle/tigerbeetle/blob/0450c32b2c3c3ab6114f3402cc601341cc8192aa/docs/coding/recipes/multi-debit-credit-transfers.md#L1-L107) | Single-debit/single-credit primitives; linked fan-out/fan-in and many-to-many control-account examples. |
| [S2: Linked events](https://github.com/tigerbeetle/tigerbeetle/blob/0450c32b2c3c3ab6114f3402cc601341cc8192aa/docs/coding/linked-events.md#L1-L46) | Chain boundaries, ordered visibility, rollback, independent chains, and failure reporting. |
| [S3: Create-transfer results](https://github.com/tigerbeetle/tigerbeetle/blob/0450c32b2c3c3ab6114f3402cc601341cc8192aa/docs/reference/requests/create_transfers.md#L35-L224) | Error precedence, ID conflicts, existing transfers, and remembered transient failures. |
| [S4: Transfer validation](https://github.com/tigerbeetle/tigerbeetle/blob/0450c32b2c3c3ab6114f3402cc601341cc8192aa/docs/reference/requests/create_transfers.md#L298-L524) | Self-transfer rejection, account/ledger checks, post/void reference checks, terminal-state errors. |
| [S5: Arithmetic and limits](https://github.com/tigerbeetle/tigerbeetle/blob/0450c32b2c3c3ab6114f3402cc601341cc8192aa/docs/reference/requests/create_transfers.md#L584-L661) | Pending/posted/combined `u128` overflow and configured balance constraints. |
| [S6: Two-phase transfers](https://github.com/tigerbeetle/tigerbeetle/blob/0450c32b2c3c3ab6114f3402cc601341cc8192aa/docs/coding/two-phase-transfers.md#L12-L135) | Reservations, partial/full posting, voiding, expiry, one-time resolution, immutable transfer records. |
| [S7: Reliable submission](https://github.com/tigerbeetle/tigerbeetle/blob/0450c32b2c3c3ab6114f3402cc601341cc8192aa/docs/coding/reliable-transaction-submission.md#L9-L54) | Client-generated IDs persisted before submission and reused across retry/restart. |
| [S8: Executable ID and alias checks](https://github.com/tigerbeetle/tigerbeetle/blob/0450c32b2c3c3ab6114f3402cc601341cc8192aa/src/state_machine.zig#L3693-L3737) | Existing/failed ID lookup precedes new-transfer checks; equal endpoints rejected. |
| [S9: Executable conflict checks](https://github.com/tigerbeetle/tigerbeetle/blob/0450c32b2c3c3ab6114f3402cc601341cc8192aa/src/state_machine.zig#L3971-L4034) | Flags-first comparison; ordinary amount equality; specialized post/void and balancing retry behavior. |

## Source requirements versus benchmark adaptations

### 1. Multiple accounts, identity overlap, and arithmetic

**Source:** A transfer has one debit and one credit; multiple linked transfers implement fan-out/fan-in. S1 explicitly reuses an account across operations and uses a control account as both credit and debit in a many-to-many transaction. Within a single transfer, equal endpoints are rejected (S4, S8). Accounts must exist and share the transfer's ledger (S4). Arithmetic must reject overflow, including combined pending-plus-posted totals; configured balance constraints count pending reservations (S5).

**Adaptation:** Replace a fixed-account ledger with a finite account-ID map and arbitrary overlapping participants across operations. Require preservation of unrelated accounts, matched debit/credit deltas, and specified rejection behavior at integer boundaries. Cross-operation identity overlap is source-grounded; Rust reference aliasing, map representation, and Verus framing obligations are our engineering choices, not TigerBeetle requirements. Do not assume all accounts in a batch are distinct or treat self-transfer as a successful no-op. Narrowing `u128` to another width would be an explicit deviation needing review.

### 2. Idempotency is payload-sensitive

**Source:** Reusing an existing transfer ID with differing fields yields field-specific conflicts, with documented error precedence. Otherwise an ordinary matching transfer returns `exists`; applications commonly handle this like `created` (S3). Lookup occurs before new-transfer account validation in the implementation (S8). Some transient failures retain the ID so later retries cannot become successful; malformed requests are not universally frozen this way (S3). Balancing and post-pending operations have specialized amount-equivalence rules, so byte-for-byte request equality is not a universal TigerBeetle rule (S3, S9).

**Adaptation:** First expose ID conflicts for an explicitly enumerated ordinary-transfer schema, and specify exact precedence among supported errors. Include retries after intervening account changes. A generic `request_id` API is a renaming of transfer identity, not upstream batch/request deduplication. If failed-ID retention is included, model it as observable state: “failure leaves the entire state unchanged” would be wrong. Either specify its supported cases or explicitly exclude it; do not silently claim full TigerBeetle semantics. Post/void retry equivalence needs separate review rather than reuse of an ordinary-request equality rule.

### 3. Linked atomic batches

**Source:** Events normally succeed independently. A linked flag joins the current event to the next; the first unlinked event terminates a chain. Multiple chains in one request are independent, and an open final chain is invalid. Execution is ordered: later members see earlier effects; a failed chain's effects are rolled back. The first failing event receives its own error and other members receive `linked_event_failed` (S2; S3 lines 44–53). Linkage itself is not retained as a persistent association (S2).

**Adaptation:** Add mixed independent events and linked chains, with repeated account IDs, intermediate-state balance checks, and late failures. Require atomic financial/transfer effects at chain scope, not whole-request atomicity or final-net-only validation. Freeze the treatment of `exists` within chains and failed-ID bookkeeping before task publication: S2's rollback statement alone does not resolve all retry-metadata interactions. A simplified model that rolls back all metadata must be labeled an adaptation, not asserted as source fidelity.

### 4. Pending → post or void

**Source:** Pending transfers increase both corresponding pending counters without changing posted counters. Posting some of the reservation releases the remainder; voiding releases the whole reservation. Resolution occurs at most once, and creates a new immutable transfer referencing the original rather than mutating its flags (S6). Resolution fields may be zero/inherited or match the pending transfer; mismatches and invalid references have distinct errors (S4, S6). Current full posting uses the pending amount or `AMOUNT_MAX`; zero-as-full belongs to old client behavior (S6). Void amount must be zero or exactly the reservation (S4). Reservation must protect balance constraints before resolution (S5, S6).

**Adaptation:** Add explicit lifecycle state alongside immutable transfer history, partial posting, full voiding, terminal-state rejection, and retry/conflict handling for resolution IDs. Explicit lifecycle representation is our design choice. Keep expiry out of initial pilots, or expose an explicit logical-time transition with its own reviewed specification; neither choice establishes wall-clock expiry correctness. Include history/counter consistency and unrelated-account preservation as benchmark obligations derived from these behaviors, not upstream proof specifications.

## Feasible verification scope and trust boundaries

The proposed **pure state kernel** is a deterministic transition over account records, transfer history, pending-resolution status, and explicitly scoped retry metadata. Finite-width arithmetic, identity overlap, conservation of transfer deltas, reservation consistency, ordered chain effects, and financial rollback are feasible Rust/Verus targets. This is a feasibility proposal, not evidence that proofs or implementations already exist.

Its assumptions must name valid initial state, serialized invocation order, and any supplied logical time. A successful kernel proof does **not** establish durable exactly-once behavior, crash-safe persistence, concurrent serialization, replicated consensus, networking, client ID persistence, or trusted-clock behavior. S7 specifically requires client persistence before submission: an in-memory deduplication map cannot meet that end-to-end requirement. Storage/serialization adapters, recovery, ID generation, and dispatch belong outside this pilot's verified boundary unless separately specified and verified. Chain atomicity in memory is not crash atomicity on disk.

## Proposed challenging pilot changes (assistant-selected)

1. **Generalize ordinary transfers to multiple accounts with conflict-aware retries.** Start from a reviewed single-transfer baseline. Add account lookup, same-account rejection, same-ledger validation, finite-width balance checks, and transfer-ID conflict results. Challenge cases: repeated participants across operations, overflow at either endpoint, exact replay after changed balances, and one ID with conflicting payloads. Acceptance must check account/history consistency and absence of duplicate financial effects. Sources: S1, S3–S5, S8–S9.
2. **Add ordered linked chains to that API.** Support fan-out/fan-in and mixed independent chains in one request. Challenge cases: shared control accounts, late failure after earlier successful members, open chains, and subsequent chains observing only committed effects. Require source-grounded chain boundaries and error attribution, plus a reviewed explicit decision on replay results and failed-ID retention. Sources: S1–S3. This tests interacting state and rollback obligations rather than merely looping over transfers.
3. **Add reservation resolution under existing retries and chains.** Introduce pending creation, partial/full post, and void while preserving ordinary-transfer behavior. Challenge cases: competing resolution IDs, replay versus conflict, partial-post remainder release, combined-counter overflow, and a resolution in a chain that later fails. Require terminal-state exclusivity and history/counter agreement; initial scope excludes automatic expiry, balancing, account closing, and imported timestamps. Sources: S3–S6. These exclusions and post/void retry normalization must be independently reviewed.

These are proposed changes, not frozen task briefs or proof/algorithm solutions. They may be piloted cumulatively, but a study must record dependencies and avoid counting correlated incremental changes as independent evidence. Reviewers should freeze each starting snapshot, supported semantic subset, expected outcomes and proof obligations, and adjudicate source ambiguities before any measured trials. Do not expand three selected pilots into a claimed independently sourced 30-task suite without that review.
