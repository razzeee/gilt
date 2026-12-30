---
title: Catch a broken change
description: Find the checkout bug that charges shipping on a $50 order even though the test passes.
---

Your store promises **free shipping on orders of $50 or more**. An agent
removed the equals sign from the checkout comparison. Run the $60 test,
then use gilt to find the order that checkout gets wrong.

This guide uses the Rust reference compiler and the Z3 solver.
[Install the tools](#install-gilt) or [skip to the example](#write-the-checkout-rule).

## Write the checkout rule

Save this as `checkout.gilt` in an empty directory. Run the commands
below in that directory. The total is in whole dollars.

```text title="checkout.gilt"
fn free_shipping(total: u64) -> bool
    ensures result == (total >= 50);
{
    total > 50
}

test large_order {
    free_shipping(60)
}
```

The `ensures` line states the [contract](/gilt/contracts/). The function
must return `true` for totals of $50 or more and `false` for smaller
orders. The expression inside the braces decides what checkout returns.

Run just the $60 test:

```sh
gilt samples checkout.gilt
```

The test passes with exit status `0`:

```text
passed; 1 tests passed
Examples only: no universal verification was performed.
```

Both `60 > 50` and `60 >= 50` are true. This test can't tell them apart.

<span id="break-the-function"></span>

## Find the failing order

Ask gilt to check the contract for every possible total:

```sh
gilt prove checkout.gilt
```

The proof fails with exit status `1`. Look for these lines:

```text wrap
free_shipping: failed (admitted input exists: sat; violation exists: sat)
error[postcondition]: postcondition of `free_shipping` does not hold
  counterexample: {"total":50}
 --> checkout.gilt:2:13
2 |     ensures result == (total >= 50);
  |             ^^^^^^^^^^^^^^^^^^^^^^^
```

The **counterexample** is an input that breaks the contract. When gilt
replays the $50 order, `total > 50` returns `false`. The contract requires
`true`, so checkout would charge shipping on an order that qualifies.

If Z3 times out or returns `unknown`, the proof is incomplete. The solver
has neither found a violation nor ruled one out.

## Repair the function

Restore the equals sign on line 4. Leave the contract and test unchanged.

```diff
-    total > 50
+    total >= 50
```

Save the file and repeat the proof:

```sh
gilt prove checkout.gilt
```

The proof succeeds with exit status `0`:

```text wrap
free_shipping: verified (admitted input exists: sat; violation exists: unsat)
passed; 1 tests passed; Z3 version 4.16.0 - 64 bit
```

The repaired function satisfies the contract for every `u64` total,
an unsigned 64-bit integer between 0 and 18,446,744,073,709,551,615.

Add a test at the end of the file. The store's policy tells us that
$50 qualifies, so the test expects `true` independently of the comparison
in the contract.

```text
test exact_minimum {
    free_shipping(50)
}
```

Run both examples:

```sh
gilt samples checkout.gilt
```

Both orders qualify. The command exits with status `0`:

```text
passed; 2 tests passed
Examples only: no universal verification was performed.
```

Next, [set up a checkout project](/gilt/guides/project/) to protect the
shipping rule and its boundary tests before an agent edits the code.

## Install gilt

If you already have the Rust reference compiler and Z3 on your `PATH`,
[check your setup](#check-your-setup). The self-hosted trial compiler
supports a [different set of commands](https://github.com/razzeee/gilt/blob/main/docs/trial-capabilities.md).

Install [stable Rust with Cargo](https://rustup.rs/), a C linker and
the [Z3 command-line solver](https://github.com/Z3Prover/z3/releases).
On Ubuntu, the `build-essential` and `z3` packages supply the linker and
solver. Build the reference compiler used here:

```sh wrap
cargo install --locked \
  --git https://github.com/razzeee/gilt \
  --rev 46dc729775fccb0c85761bdba651ba9a13d3cb02 \
  --bin gilt gilt
```

Cargo reports `Installed package` and exits with status `0`. If your
shell can't find `gilt`, add Cargo's binary directory to `PATH`. On Linux
and macOS the default is `$HOME/.cargo/bin`.

### Check your setup

```sh
gilt --version
z3 --version
```

Each command prints its version and exits with status `0`. These are the
versions used here:

```text
gilt 2026.12.0-alpha.1
Z3 version 4.16.0 - 64 bit
```

If your shell can't find `z3`, add its directory to `PATH` and repeat
the check.

Return to [the checkout rule](#write-the-checkout-rule). If both tests
already pass, [set up a checkout project](/gilt/guides/project/).
