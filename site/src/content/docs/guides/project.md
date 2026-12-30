---
title: Set up a checkout project
description: Save the shipping contract and independent examples in Git so you can check later changes against them.
---

Turn the [repaired checkout function](/gilt/start/#repair-the-function)
into a project. You'll commit the store's rule and examples so a reviewer
can check whether a patch still gives a $50 order free shipping.

You need [the Rust reference compiler and Z3](/gilt/start/#install-gilt)
and Git with your name and email configured. Start in an empty directory.

## Create the project

```sh
gilt init checkout
cd checkout
cat gilt.json
```

Look for `init: passed`. The manifest `gilt.json` tells gilt where to
find the source files and what to check. Leave it unchanged. Under
`verify`, you'll see:

```json
{
  "contracts": "contracts.json",
  "denyWarnings": true,
  "examples": {
    "src/main.gilt": "expected.gilt"
  },
  "proof": "required"
}
```

The project requires a proof and treats warnings as errors. Replace the
starter example in the next three files.

## Separate the examples

Put the repaired function and its $60 test in `src/main.gilt`. The extra
parentheses match the format that `gilt verify` checks.

```text title="src/main.gilt"
fn free_shipping(total: u64) -> bool
    ensures (result == (total >= 50));
{
    (total >= 50)
}

test large_order {
    free_shipping(60)
}
```

Move the $50 test into `expected.gilt` and add the two neighboring
totals. Use the store's policy to choose the answers. A $49 order pays
shipping, so `!` makes the test pass when the function returns `false`.
Both $50 and $51 qualify, so each test expects `true`.

```text title="expected.gilt"
test below_minimum {
    !(free_shipping(49))
}

test exact_minimum {
    free_shipping(50)
}

test above_minimum {
    free_shipping(51)
}
```

## Protect the contract

Replace `contracts.json` with this snapshot. Each key names a source
file. Check the signature and [contract](/gilt/contracts/) against the
store's rule. `requires` is empty so every `u64` total counts. The `>=`
in `ensures` includes exactly $50.

```json title="contracts.json"
{
  "src/main.gilt": {
    "schema_version": 1,
    "semantics": "proof-pure-unsigned-v2",
    "functions": {
      "free_shipping": {
        "parameters": [["total", "u64"]],
        "returns": "bool",
        "requires": [],
        "ensures": ["(result == (total >= 50))"]
      }
    }
  }
}
```

## Verify and commit

```sh
gilt verify
```

The $60 test, all three independent examples and the proof must pass.
Look for these lines and exit status `0`:

```text wrap
passed  test  src/main.gilt
passed  trusted-example  src/main.gilt::below_minimum
passed  trusted-example  src/main.gilt::exact_minimum
passed  trusted-example  src/main.gilt::above_minimum
verified  function  src/main.gilt::free_shipping
passed  proof  src/main.gilt
verify: passed
```

Git skips empty directories. Keep `tests` in the checkout because the
manifest lists it as a source directory. Keep the starter benchmark in
`benches` separate from the checkout tests. Inspect the staged files:

```sh
git init
touch tests/.gitkeep
git add gilt.json contracts.json expected.gilt src/main.gilt
git add tests/.gitkeep benches
git diff --cached
```

Once you've checked the rule and the expected answers, save them:

```sh
git commit -m "Give orders of at least 50 dollars free shipping"
git status --short
```

Git prints the commit ID and `git status --short` prints nothing.
Stay in `checkout` to [review an agent's change](/gilt/agent-review/).
