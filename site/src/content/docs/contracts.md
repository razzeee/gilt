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
{
    x + 1
}

test last_step {
    advance(254) == 255
}
```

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

See the [scalar language reference](https://github.com/razzeee/gilt/blob/main/docs/language.md)
for arithmetic, evaluation order and type rules.
