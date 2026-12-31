---
title: Write a contract
description: Define valid inputs and required results for a scalar function in gilt.
---

Suppose a counter must advance by one. A `u8` can hold 0 through 255.
What should happen at 255? Decide that before writing the function.

## Restrict the input

If the caller must stop before 255, express that obligation with `requires`.
Use `ensures` to say what the caller gets back.

```text
fn advance(x: u8) -> u8
    requires x < 255;
    ensures result == x + 1;

test last_step {
    advance(254) == 255
}
```

The compiler uses `x + 1` as the body. You can omit the body when the
first `ensures` equates `result` to an expression that does not use
`result`. The compiler still checks for overflow and verifies any other
postconditions. Add an explicit body if you want to compute the answer
another way.

`advance(255)` violates the precondition. A caller must establish that
the input is below 255 before making the call. The proof of `advance`
only covers inputs that satisfy `requires`.

## Accept every byte

If the counter should stop at 255, give that input a defined result instead.
This alternative accepts all 256 bytes:

```text
fn advance(x: u8) -> u8
    ensures result == (if x == 255 { 255 } else { x + 1 });
{
    if x < 255 { x + 1 } else { 255 }
}

test at_limit {
    advance(255) == 255
}
```

Only the selected branch runs, so the body never evaluates `255 + 1`.
To try either version, save it by itself as `counter.gilt` in an empty
directory and run `gilt check counter.gilt`. This single-file command
checks the small input domain exhaustively. Run `gilt test counter.gilt`
to execute the example too.

## Count down

Save this function as `down.gilt`:

```text
fn down(n: u8) -> u8
    ensures result == 0;
    decreases n;
{
    if n == 0 { 0 } else { down(n - 1) }
}
```

Run `gilt check down.gilt` to try all 256 inputs. With Z3 installed,
run `gilt prove down.gilt` to check the base case and the recursive step.
The step can use the promise that `down(n - 1)` returns zero because
`n - 1` is a smaller byte. Change the call to `down(n)` and run the proof
again. The argument stays the same, so the termination check fails.

## Review the promise

An assertion like `result >= x` alone would let a counter stay at zero
forever when started at zero. Try to name a wrong implementation that
would still pass your contract. Add a requirement or an independent example
that rules it out.

Save this withdrawal as `debit.gilt`:

```text
fn debit(balance: u64, amount: u64) -> u64
    ensures result <= balance;
{
    0
}
```

Run `gilt contract-quality debit.gilt` with the Rust compiler and Z3.
For each function, gilt looks for one admitted input with two different
results. It checks both against every `ensures` clause. For example, a
withdrawal of 30 from 100 permits both 0 and 70. Z3 can choose another
example. Change the body to `balance` and run the command again. The
contract still permits the same answers.

The report says `balance: results` because changing the balance changes
which results are legal. The result domain is `restricted`: a balance of
100 rules out 101. Remove the `ensures` clause and run the command again.
Now the result is `unrestricted`: every value of the return type is legal
for every admitted input.

Restore `ensures result <= balance;`. The report says `amount: absent`.
Add `requires amount == amount;` and it changes to `amount: irrelevant`.
Varying the amount alone cannot change admission or the permitted results.
Replace that requirement with `requires amount <= balance;`. Now `amount`
affects `admission`, and `balance` affects `both`. gilt compares permitted
results only when both inputs are admitted.

Run `gilt contract-quality debit.gilt --strict`. Multiple legal results
and absent or irrelevant parameters each cause exit status 1 under this
policy. Without `--strict`, they produce advice and the command succeeds.
Remove the `requires` clause before continuing.

Replace the `ensures` clause with this rule:

```text
ensures result == (if amount <= balance { balance - amount } else { balance });
```

Now the only permitted balance for that withdrawal is 70. Run
`gilt contract-quality debit.gilt --json` again. `exactly-one` means the
contract admits at least one input and permits exactly one safe result for
each admitted input. Run `gilt prove debit.gilt` to see why the unchanged
balance fails the new rule.

The rule `ensures result == balance;` also gives `exactly-one`. It would
leave 100 after a withdrawal of 30. Keep independent examples that expect
70 for that withdrawal, 0 for a withdrawal of 100 and 100 for one of 101.

If gilt finds two answers, it reports `multiple`. It also checks whether
every admitted input has an answer. For example, `ensures x;` on a Boolean
input and result allows both answers for `true`. The `no_result` field
shows that `false` allows neither answer.

`empty-domain` means no input satisfies the preconditions safely. `no-result`
shows an admitted input for which no result of the declared type satisfies
all the postconditions safely. These findings are advisory. A timeout or
failed replay reports `incomplete` and exits with status 1.

## Compare two withdrawal contracts

Save the exact withdrawal rule above in `old.gilt`. Copy it to `new.gilt`
and add `requires amount > 0;` before `ensures`. With the Rust compiler
and Z3, run:

```sh
gilt contract-compare old.gilt new.gilt --function debit --json
gilt contract-compare new.gilt old.gilt --function debit
```

The first command reports `lost-input` with `amount` equal to zero and
exits with status 1. The reverse change is `compatible`: every previously
admitted input still qualifies, and every new answer on those inputs
satisfies the old rule. A stronger rule can still allow several answers.
If the change permits a wrong balance, `new-result` shows the input and
balance. Only a proof in both directions gives `equivalent`.

Each revision uses its own helpers. Both contracts must admit inputs,
evaluate safely and allow at least one result per admitted input. Otherwise
gilt reports `invalid-contract`. A timeout, an unknown solver answer or an
unsupported comparison such as a changed signature gives `incomplete`.
Both outcomes require review and exit with status 1.

The command compares one function. It leaves exact baseline checks unchanged.
Review changes to protected helpers and prove the implementation and its
callers separately.

See the [scalar language reference](https://github.com/razzeee/gilt/blob/main/docs/language.md)
for arithmetic, evaluation order and type rules.
