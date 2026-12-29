# What can an agent change and still pass verification?

**Status:** Draft for review. The examples below describe proposed behavior.

## Why use gilt?

Tell the agent what must stay true. Give it room to rewrite the code.
Use gilt to check the change against the requirements you reviewed.

Suppose you ask an agent to speed up withdrawals. You start with $100,
withdraw $30 and expect $70. This function leaves you with nothing:

```gilt
fn debit(balance: u64, amount: u64) -> u64
    ensures result <= balance;
{
    0
}
```

The proof can pass. You asked for a balance that never increases. Zero
satisfies that rule. So does returning the original balance every time.

Before handing off the work, ask what else the contract permits. For
`balance = 100` and `amount = 30`, gilt should be able to show two legal
answers, such as `0` and `70`. You decide whether both are acceptable.
For this account, subtract the requested amount when funds suffice and
leave the balance unchanged otherwise:

```gilt
ensures result == (if amount <= balance { balance - amount } else { balance });
```

Now the same broken body must fail. Keep independent examples for a partial
withdrawal, an exact withdrawal and insufficient funds. Even a contract
with exactly one answer can specify the wrong policy.

## Review workflow

1. Write down what the caller can rely on. Try a deliberately wrong
   implementation before accepting the requirement.
2. Save the reviewed contract, its dependencies and independent examples
   in a trusted revision. Select the compiler and review checks separately.
3. Give the agent the implementation task. Check its patch against that
   revision. If a promise changes, show which callers or results it affects.
4. Inspect the evidence for the code you ship. A source proof alone says
   nothing about a browser sending dollars where the function expects cents.

## Requirements

### 1. Find gaps in a contract

- [REQ-quality] For one admitted input, seek two distinct, well-typed results that both satisfy every postcondition safely. Ignore the candidate body. Replay both results against the contract and report the input, results and source locations. Distinguish a unique result per admitted input from inconsistent conditions, an empty input domain and an incomplete check. Require existence as well as uniqueness before claiming exactly one result.
- [REQ-influence] Distinguish an unrestricted result from several allowed results. Identify parameters absent from the contract separately from those proved irrelevant to admission and permitted results. Treat intentional freedom as advisory unless the reviewer requests strict checking.
- [REQ-alternatives] Try bounded substitutions such as zero, the unchanged balance and a special case for amount 7. Report which alternatives satisfy the contract, which independent examples reject them and which checks remain incomplete. A surviving alternative need not be a defect. Rejecting every alternative does not establish completeness.

### 2. Return related values together

- [REQ-records] Use the named immutable records in the [data types specification](../data-types-collections/spec.md) for a single transfer result with sender balance, recipient balance and acceptance. Preserve nominal types and field identity in contracts, diagnostics and public interfaces. Reject missing, duplicate, unknown and mistyped fields. An update must leave the original record intact.
- [REQ-transfer] Accept a transfer if and only if the caller has authorization, the amount is positive, the sender has sufficient funds and the recipient has room. On success, return true and debit and credit the same amount. On rejection, preserve both balances and return false. Check conservation using exact differences so adding two valid balances cannot overflow the check. Cover zero, a full recipient and a sum above the maximum `u64`.

### 3. Reuse reviewed requirements

- [REQ-spec] Allow a named pure predicate to define transfer eligibility once for multiple contracts. Protect the predicate definition, referenced types and all direct and indirect definitions that determine its meaning. Resolve names in the trusted revision. Reject cycles and missing definitions. Changes to protected definitions require explicit review even when the public contract passes a compatibility check. Leave unrelated implementation bodies editable.
- [REQ-trust] Compare against independently selected review inputs before reuse of any cached result. Invalidate affected checks after a dependency edit. A clean run and an incremental run must agree on outcome and diagnostics. Check conservation and unauthorized transfers independently of the eligibility predicate.

### 4. Explain what verification covered

- [REQ-scope] Offer the same explicit operations for files and projects: `check` checks types, `test` runs examples, `prove` checks contracts, `verify` runs the full review policy and `build` produces artifacts. Identify the selected sources and policy. Require explicit review inputs for a protected single-file check. Never claim project coverage for a file.
- [REQ-migration] Follow the [standalone release migration](../standalone-release/spec.md). Rename every tracked `.proof` source to `.gilt` once, including fixtures and archived copies. Stop on collisions or ambiguous mappings. Update live path references and verify original source hashes, contract values, expected results and measurements. Preserve baselines, historical commits, tags, signed and hash-bound records and frozen protocols. Document each bound legacy path's mapping and verify the original bytes. Write `source.gilt` in new evidence and read historical `source.proof` records. Keep policy names such as `verify.proof`. From the first trial, reject legacy source inputs explicitly, including during discovery. Ship no migration command. Preserve legacy file enumeration on `.gilt`. Introduce consistent command meanings through explicit version selection. Provide a named exhaustive operation and a migration example for legacy file checks. Reject unsupported combinations before running a weaker check.
- [REQ-evidence] Human, JSON and supported JSONL output must agree on scope, outcomes and exit status. Separate examples, exhaustive enumeration, bounded exploration, symbolic proof, certificate replay and executable validation. Show bounds, assumptions and skipped work. Fail required checks on unsupported inputs, timeouts, unknown answers and checker failures.

By default, protected verification requires the reviewed inputs, formatting,
types, configured lint rules, source and independent examples, and proofs of
declared contracts and invariants. The reviewer can also require certificate
replay or validation of a specific build. Report each omitted check explicitly.

### 5. Check sequences of changes

- [REQ-state] Prove that at least one initial state exists, every initial state satisfies the invariant and each allowed step preserves it for every state satisfying the invariant and every admitted event. Check transition safety and definedness. Fail induction if no state admits any step, while allowing individual terminal states. Distinguish a failing initial state from a failing step. An induction counterexample may start in an unreachable state.
- [REQ-history] Replay concrete histories from an initial state. For search, start a request, cancel it, start another and deliver the old response. The old response must neither publish results nor clear the new request. Report event domains, depth and any cutoff. Keep this evidence separate from induction. Neither check establishes eventual completion or scheduler fairness.

### 6. Explain changes to a promise

- [REQ-compat] Keep exact baseline matching as the default. In an opt-in comparison, prove that every previously admitted input remains admitted and that, on those inputs, every newly permitted result satisfied the old guarantee. Check both directions to claim equivalence. Evaluate each revision with its own definitions. Require safe, satisfiable contracts and verify the candidate implementation and affected callers separately.
- [REQ-review] Permit proved compatible changes under an explicit review policy. Require review for newly rejected inputs, newly permitted results on old inputs, changed public shapes, unresolved dependencies or inconclusive comparisons. Show a concrete input and result where available. Never rewrite the trusted baseline automatically.

For example, a withdrawal that previously accepted zero and returned the
same balance cannot start requiring a positive amount without review.
Conversely, an implementation that now also handles zero can preserve
the old promise to callers who always passed a positive amount.

### 7. Check what ships

- [REQ-executable] Apply the [independent verification specification](../independent-verification/spec.md) to the transfer workflow. Bind replay to the reviewed obligation and executable checks to the exact artifact, target and entry point. State which components remain trusted. Refuse publication if required evidence is missing, stale or outside the supported fragment.
- [REQ-portability] Run the same pure policy through native, JavaScript and Wasm where supported. Compare each result with independent expected values, including rejection and boundary cases. Report unsupported targets explicitly. Compare the production and standalone compilers on shared inputs. Preserve existing browser record behavior. Never infer universal equivalence from matching examples.

## Delivery and limits

Start with the scalar withdrawal. It exercises contract quality and
compatibility without waiting for records. Use the transfer to test
structured results and shared predicates together. Use search to test
history and induction separately. Reuse these cases in the command
reference and the guide to reviewing an agent's change.

Keep the existing record and independent verification specifications as
the source of truth for layouts and supported proof fragments. This work
does not define a new scheduler, prove host I/O or retire either compiler.
Syntax, command version selection and default resource budgets remain open
for review. Saving this draft does not authorize implementation.
