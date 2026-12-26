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
