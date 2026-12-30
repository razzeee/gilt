---
title: The $60 test passes. The $50 order fails.
description: See how gilt finds the checkout bug that denies free shipping on a $50 order.
template: splash
hero:
  tagline: |
    gilt is an experimental programming language for agent-written software.
    Its compiler checks whether a change still meets your requirements.
  image:
    html: '<img src="/gilt/royal-decree.png" width="192" height="84" alt="">'
  actions:
    - text: Run this example locally
      link: /gilt/start/
    - text: Review an agent's change
      link: /gilt/agent-review/
      variant: minimal
---

Your store promises **free shipping on orders of $50 or more**. The
[contract](/gilt/contracts/) on the `ensures` line says exactly that.
An agent removed the equals sign from the comparison in the function body.

<div class="checkout">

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

<div>

## Recorded test: passed

`gilt samples` checks the $60 order. Both `60 > 50` and `60 >= 50`
are true, so the test misses the change.

## Recorded proof: failed

`gilt prove` finds a counterexample and replays `free_shipping(50)`.
At exactly $50, `total > 50` is false.

**Expected:** `true`, free shipping.<br>
**Actual:** `false`, the customer pays for shipping.

</div>
</div>

## Restore the equals sign

Change the body back to `total >= 50`. The proof now succeeds for every
unsigned 64-bit total this function accepts.

What if the agent changes **both** comparisons to `total > 50` instead?
The $60 test still passes. The proof passes too, because the function meets
the new contract. The customer still pays for shipping at $50. That's why
reviewers check the patch against the original contract.

## Checkout tutorial

<ul class="tutorial">
  <li><a id="write-the-checkout-rule" href="/gilt/start/#write-the-checkout-rule">Write the checkout rule</a></li>
  <li><a id="break-the-function" href="/gilt/start/#find-the-failing-order">Find the failing order</a></li>
  <li><a id="repair-the-function" href="/gilt/start/#repair-the-function">Repair the function</a></li>
  <li><a id="install-gilt" href="/gilt/start/#install-gilt">Install gilt</a></li>
</ul>

See [benchmark results and methodology in Split](https://razzeee.github.io/language-benchmarks/).
