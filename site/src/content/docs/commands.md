---
title: Project commands
description: Choose a gilt project command and interpret its output in a terminal or CI.
---

Run these commands in a project created with `gilt init DIRECTORY`.
The nearest `gilt.json` up to the Git root defines the project.

| Command | What it does |
| --- | --- |
| `gilt check` | Checks types without proving contracts. |
| `gilt test` | Runs tests in project sources. Only `verify` adds the independent examples in `verify.examples`. |
| `gilt fmt --diff` | Previews formatting changes. Use `gilt fmt` to write them. |
| `gilt lint --deny-warnings` | Fails on contract warnings. |
| `gilt verify` | Checks formatting, types, lint, examples and proofs. |
| `gilt bench` | Times named benchmark cases with the interpreter by default. |
| `gilt doc` | Prints module and function documentation. |
| `gilt skills` | Prints the agent guide bundled with this compiler. |

## Build a standalone compiler

In the gilt repository on GNU/Linux, install GCC and Z3. Choose two new
directories for the compiler stages:

```sh
bootstrap/gilt bootstrap first
first/gilt rebuild second
second/gilt prove examples/unions.gilt
```

The second compiler checks the union example with Z3. It can build
single-file programs without Cargo. Use the Cargo build for the project
commands on this page. See the [standalone guide](https://github.com/razzeee/gilt/blob/main/docs/profiling.md#standalone-compiler)
for supported targets and limits.

## Choose a build target

Both compilers default to a native executable for the host. In the gilt
repository, choose a new output directory and run:

```sh
gilt build --list-targets
gilt build examples/transfer.proof --baseline examples/transfer.contracts.json \
  --emit exe --out transfer-app
printf '1 42 0 7 1\n' | transfer-app/program
```

The runner prints `35` for a debit of 7 from 42. The build proves the
source contracts. Running this input checks one result of the executable.

The listing shows the target, output kind, backend and tool availability.
`missing` names a tool to install. `unsupported` means the compiler cannot
produce that output for the target. Check the separate verification line
for Z3. The standalone compiler also needs Node for JSON baselines.

Use `--target web` or `--target wasm` for a module. Both default to
`--emit module`. Omit `--emit` when using `--target both` to get a native
executable and a JavaScript module. You can also repeat `--target`:

```sh
gilt build examples/transfer.proof --baseline examples/transfer.contracts.json \
  --target web --target wasm --out transfer-modules
```

This publishes `program.mjs` and `program.wasm` together. The compiler
lists the selected targets on standard error and builds each one once.
`--target all --emit module` selects every supported module target.
Omit `--emit` with `--target all` to include executables too. A missing
tool or a failed target leaves the output directory unpublished.

## Build a byte function with LLVM

The production compiler defaults to C for native builds. With Clang 15
or newer on `PATH`, `--backend llvm` emits `program.ll` and compiles it
at `-O2`. If Clang is missing, the build fails. Use `--backend c` to
select C explicitly.

```sh
echo 'fn half(x: u8) -> u8 ensures result == x / 2; { x / 2 }' > half.gilt
gilt baseline half.gilt --out half.json
gilt build half.gilt --baseline half.json --backend llvm --out half-app
printf '0 255\n' | half-app/program
```

The runner prints `127` for this input. The source proof covers the
contract for every byte. LLVM builds accept one `u8 -> u8` function
without `requires`. Its body can use the argument, byte constants and
checked `+`, `-`, `*`, `/` and `%`.

## Build an integer function without native build tools

On Linux x86-64, the production compiler can write an ELF executable
directly. It still needs Z3. The direct backend accepts one function
with one parameter and no `requires` clause. The parameter and result
must both be `u8` or both be `u64`. The body can use the parameter,
integer literals and checked `+`, `-`, `*`, `/` and `%`. The build fails
if any input can cause overflow, underflow or division or remainder by zero.

```sh
echo 'fn digit(x: u64) -> u64 ensures result < 10; { x % 10 }' > digit.gilt
gilt baseline digit.gilt --out digit.json
gilt build digit.gilt --baseline digit.json --backend direct --out digit-app
printf '0 18446744073709551615\n' | digit-app/program
```

The runner prints `5` for the largest `u64`. It exits with status 4 for
out-of-range input and status 3 if a runtime arithmetic check fails.
The build report records the source proof and leaves executable validation
marked `not-run`.

## Select a test

```sh
gilt test --list
gilt test --exact src/main.gilt::seven
```

Use `gilt test --failed` to rerun failures from the last completed
selection. Run `gilt verify` without a path for a full project check.

Passing a file directly to `gilt check` or `gilt test` selects the older
single-file behavior, which includes exhaustive checks. Use
`gilt check src/main.gilt --edition 1` for the project type checker.

## Read results in CI

`gilt verify --json` writes a single schema v2 document. With `--jsonl`,
read through the final summary. A missing summary means the run was
interrupted. Counterexample integers are decimal strings in JSON.

| Exit code | Meaning |
| --- | --- |
| `0` | The selected checks passed. |
| `1` | A check failed. |
| `2` | The command or project configuration was invalid. |
| `3` | The run was incomplete. A proof could still be unresolved. |

Accept only exit code `0`. For the available flags, run `gilt help --json`.
