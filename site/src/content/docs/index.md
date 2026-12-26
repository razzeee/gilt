---
title: Catch a broken change
description: Run a passing test, find the input that breaks a gilt contract, and repair the function.
---

Should a function that recognizes `7` also accept `8`? A test for `7` alone
can't tell you. In gilt, you can write down exactly when the function should
return `true`. The compiler can then find an input that breaks that promise.

## Install gilt

If you already have `gilt` and [Z3](https://github.com/Z3Prover/z3/releases)
on your `PATH`, skip to [Create a project](#create-a-project).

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

## Create a project

Choose a directory where `seven` doesn't exist yet.

```sh
gilt init seven
cd seven
gilt verify
```

Look for `verify: passed`. Open `src/main.gilt`:

```text title="src/main.gilt"
fn matches_byte(x: u8) -> bool
    ensures (result == (x == 7));
{
    (x == 7)
}

test seven {
    matches_byte(7)
}
```

The `test` checks one input. The `ensures` clause states a **postcondition**:
for every byte from 0 through 255, the result must be true exactly when
the input equals 7.

## Break the function

Change only the expression between the function's braces. Leave `ensures`
and the test alone.

```diff
-    (x == 7)
+    (x >= 7)
```

Save the file and run these commands from the `seven` directory:

```sh
gilt test
gilt verify
```

`gilt test` passes. The function still accepts 7. `gilt verify` fails in
two places:

* The independent `upper_neighbor` example in `expected.gilt` calls
  `matches_byte(8)` and expects `false`.
* The proof finds a **counterexample**, an input where the function
  violates its postcondition. You might see:

```text
error[postcondition]: postcondition of `matches_byte` does not hold
 --> src/main.gilt:2:13
  counterexample: {"x":8}
```

The diagnostic points to the promise that failed. Trace the input through
the body: `8 >= 7` is true, but `8 == 7` is false. Any byte above 7
demonstrates the same bug.

## Repair the function

Restore `(x == 7)` in the body and run `gilt verify` again.
You should see `verify: passed`. Leave `contracts.json` and `expected.gilt`
unchanged. They preserve the original requirement while you edit the code.

The proof covers this source function. If you compile it for a browser or
a native program, test the compiled output too.
