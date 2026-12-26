---
title: Catch a broken change
description: Find the checkout bug that charges shipping on a $50 order even though the test passes.
---

Your store promises **free shipping on orders of $50 or more**.
A $60 order qualifies. What happens when a customer spends exactly $50?

## Write the checkout rule

Save this as `checkout.gilt`. For this example, prices are in whole
dollars. `u64` means a nonnegative integer and `bool` means `true` or `false`.

```text title="checkout.gilt"
fn free_shipping(total: u64) -> bool
    ensures result == (total >= 50);
{
    total >= 50
}

test large_order {
    free_shipping(60)
}
```

The `ensures` line is the store's promise. The code inside the braces
decides what checkout actually does. The test checks a single $60 order.

If you need the tools, [install gilt and Z3](#install-gilt) first.
In the directory where you saved the file, run:

```sh
gilt prove checkout.gilt
```

Look for `free_shipping: verified` and `1 tests passed`. The test passed,
and gilt proved that the function follows the rule for every possible total.

## Break the function

Remove the `=` on line 4. Leave the promise and the test alone.

```diff
-    total >= 50
+    total > 50
```

Save the file and run `gilt prove checkout.gilt` again. The $60 test
still passes, but the proof fails. Look for this line:

```text
counterexample: {"total":50}
```

A **counterexample** is an input that breaks the promise. At exactly $50,
the store promises free shipping, but checkout would charge for it.

## Repair the function

Restore `total >= 50` on line 4 and run `gilt prove checkout.gilt` again.
You should see `free_shipping: verified`.

As a final check, add this test at the end of the file and rerun the
command. Both tests should pass.

```text
test exact_minimum {
    free_shipping(50)
}
```

The proof covers the function. In a web app, also test that checkout
passes the total in the right units and displays the right shipping cost.

## Install gilt

If you already have `gilt` and [Z3](https://github.com/Z3Prover/z3/releases)
on your `PATH`, you're ready to [run the example](#write-the-checkout-rule).

To build the compiler, install [stable Rust with Cargo](https://rustup.rs/)
and a C linker. Install the Z3 command-line solver separately. On Ubuntu,
`sudo apt install build-essential z3` supplies the linker and solver.
Run these commands in a terminal:

```sh wrap
cargo install --locked \
  --git https://github.com/razzeee/gilt \
  --bin gilt gilt
gilt help
z3 --version
```

If your shell can't find `gilt`, add Cargo's binary directory to `PATH`.
On Linux and macOS the default is `$HOME/.cargo/bin`. If Z3 lives outside
`PATH`, set `GILT_Z3` to the full path of its executable.

Return to [the checkout rule](#write-the-checkout-rule).
