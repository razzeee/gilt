# Reducing repetition in transfer contracts

Start with [`can_transfer`](../examples/transfer.gilt#L1-L5). Its
`ensures` clause already gives the exact Boolean expression to return.
Generating the body from that clause would remove one copy and keep the
policy visible in contract review. The separate question is how to check
whether the policy accepts the right transfers.

## What the example checks

[`debit` and `credit`](../examples/transfer.gilt#L7-L19) call
`can_transfer` in their bodies. Both contracts repeat its three checks.
[`transfer_laws`](../examples/transfer.gilt#L21-L28) states the rejection
cases independently and specifies both balances on success and failure.
It also checks conservation and the effect of missing authorization.

Those claims differ in strength. Suppose both functions always return
their starting balances. They meet the directional bounds, conserve the
total and leave unauthorized transfers unchanged. They fail the exact
law at `(100, 20, 30, true)`: the
[permitted transfer](../examples/transfer.gilt#L30-L32) requires `(70, 50)`.

The [modular verifier](modular-verification.md#acceptance-rules) reasons
about calls through proved postconditions and result ranges. If only the
directional bounds remain, it can admit the unchanged balances even when
the bodies are correct. That can produce
[`contract-insufficient`](modular-verification.md#weak-contracts-and-counterexamples)
when the concrete query rules out a real failure.

## Evidence from the papers

### Executing a specification

Kuncak, Kneuss and Suter show two ways to execute a `choose` expression.
Leon synthesizes a complete implementation for sorted list insertion.
For membership in a tree with a cache, it generates code for the empty
tree and cache hit. A cache miss leaves a constraint for a solver to
answer at run time. See [Executing Specifications Using Synthesis and
Constraint Solving, section 2, `insert` and `contains`][execute].

### Deriving a body from an equality

Kneuss and colleagues give a rule for a top-level equality `x = t` when
the output `x` does not occur in `t`. Substitute `t` for `x` in the
remaining constraints and compute `t` for that output. Their solution
must satisfy the relation and preserve every feasible input under the
path condition. See [On Integrating Deductive Synthesis and Verification
Systems, sections 4.1 and 4.2 and Figure 1, One-point][synthesis].

### Deriving facts from code and proving separate laws

Vazou and colleagues reflect a function definition into its result
type. A call then supplies an instance of the defining equation to the
prover. For lists, they check totality of the reflected functions and
state distinct laws such as associativity of append. The proofs supply
case splits and induction hypotheses. See [Refinement Reflection:
Complete Verification with SMT, sections 2.2 and 2.5][reflection].

### Inferring candidate contracts

Nimmer and Ernst compare two annotation assistants for Java. Houdini
repeatedly discards candidates the static checker cannot establish.
Omitting a needed candidate can eliminate others that depend on it.
Daikon tests templates against observed values at procedure entry and
exit. Its results depend on the executions supplied. The authors used
their own reimplementation of Houdini in the study. See [Invariant
Inference for Static Checking: An Empirical Evaluation, sections 2.2
and 2.3][inference].

### Testing the specification itself

Goldweber and colleagues use proofs to check which inputs and outputs
a specification admits or excludes. They also mutate the specification.
When checking a fixed implementation, they filter out equivalent and
weaker variants because the original proof already covers them. Across
six verified systems, sanity checks and follow-up proofs exposed five
specification bugs. The implementations appeared correct in all five
cases. See [IronSpec, sections 4.2, 4.3.2 and 5.1][iron].

## Recommendations for gilt

1. **Try body generation on `can_transfer` first.** Use the reviewed
   right-hand side of `result == expression` when it contains no `result`
   and passes ordinary body checks. Require safety for every admitted
   input and prove all remaining clauses. Decline generation if that
   fails. This case needs neither search nor a solver at run time.
   Keep conservation in the contract. The
   [arithmetic rules](language.md#execution-and-specification-arithmetic)
   allow a mathematical sum there, while adding two maximum `u64`
   balances in a body would overflow on the
   [existing test input](../examples/transfer.gilt#L50-L52).

2. **Share the decision but keep an independent law.** In a separate
   proposal, let the exact balance contracts call `can_transfer`.
   Keep its exact postcondition and the explicit rejection cases in
   `transfer_laws`. This removes two copies of the guard while giving
   modular callers the decision rule. It also makes the balance
   contracts depend on the same helper as the bodies. The independent
   law can still catch a wrong decision that changes the balances.
   Compare the proposal against the
   [reviewed expressions](../examples/transfer.contracts.json).
   [Baseline comparison](language.md#contract-baselines) rejects even
   equivalent rewrites. Treat this as a contract change.

3. **Keep inferred facts separate from accepted requirements.** A
   reflected equation describes the current body. A suggested bound
   such as `result <= sender` also fits a debit that does nothing.
   Show the origin of each suggestion and require review before using
   it as a guarantee. A [default baseline](language.md#contract-baselines)
   omits bodies. The Rust compiler's `--pin-dependencies` can freeze
   helpers called by contracts, at the cost of reviewing body edits too.

## Transfer experiment

The Rust reference compiler and Z3 4.16.0 checked copies of the
[transfer example](../examples/transfer.gilt). The source, reviewed
baseline and expected results stayed unchanged. The experiment generated
ordinary gilt source outside the compiler. It did not add language syntax.

### Derive the body and share the predicate

Taking the right side of the [reviewed equality](../examples/transfer.contracts.json#L26-L28)
as the body of `can_transfer` reproduced the original file byte for byte.
Both `prove` and `prove --modular` verified all four functions against the
baseline and passed all seven tests. Changing `<=` to `<` in the body's
recipient capacity check failed the `can_transfer` postcondition in both modes.

To reproduce the second variant, copy the example to `shared.gilt`.
In the exact postconditions of `debit` and `credit`, replace the condition
after `if` with `can_transfer(sender, recipient, amount, authorized)`.
Keep the helper contract, bodies, laws and tests unchanged.

```sh
gilt contract-compare examples/transfer.gilt shared.gilt --function debit
gilt contract-compare examples/transfer.gilt shared.gilt --function credit
gilt prove shared.gilt
gilt prove shared.gilt --modular
gilt prove shared.gilt --baseline examples/transfer.contracts.json
```

Both comparisons reported `equivalent`, which checks both directions.
Both proof modes verified all four functions and passed all seven tests
without a baseline. The last command rejected the changed contract with
`contract-changed`, as did its modular counterpart. Adopting the shorter
contracts still requires review.

### What the independent laws caught

In separate copies of `shared.gilt`, change both the helper's contract
and its body. Run both proof modes without a baseline to isolate what
the laws and tests detect.

- **Reject an exact fit.** Replace `<=` with `<` in the recipient capacity
  check. Both modes failed `transfer_laws` for an authorized transfer of
  1 from a sender with 1 to a recipient with 18446744073709551614.
  The recipient could accept the last unit.
- **Reject zero.** Require `amount > 0` as well. Both modes passed all
  proofs and seven tests. A separate test calling `can_transfer(0, 0, 0, true)`
  failed in both modes. `contract-compare` on `can_transfer` found the
  same input and reported a newly permitted `false`. The balances alone
  cannot distinguish these decisions. The original contract accepts zero.
  Confirm that policy before making it an independent requirement.

### What the examples suggest

All five explicit debit expectations in the example satisfy
`result <= sender`. To test that candidate bound, remove the exact
balance postconditions and the final case split in `transfer_laws`.
Keep the directional bounds, conservation and authorization law.
Make `debit` return `sender` and `credit` return `recipient`.

The inline proof passed with the tests set aside. `contract-quality`
replayed two legal results for each balance contract. Restoring the tests
exposed failures in `permitted_transfer` and `full_balance_transfer`.
Separately, restoring only the exact law exposed an authorized transfer
of 1 from a balance of 1 to an empty account. The bound fits every
observed debit and still permits an implementation that moves no money.

[execute]: https://lara.epfl.ch/~kuncak/papers/KuncakETAL13ExecutingSpecificationsSynthesisConstraintSolvingInvitedTalk.pdf
[synthesis]: https://arxiv.org/pdf/1304.5661
[reflection]: https://arxiv.org/pdf/1711.03842
[inference]: https://www.cs.kent.edu/~jmaletic/cs63902/Papers/Ernst02.pdf
[iron]: https://www.usenix.org/system/files/osdi24-goldweber.pdf
