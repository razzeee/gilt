---
name: gilt
description: Use when writing or repairing gilt .gilt, .proof or .vts files, previewing edits, interpreting counterexamples, or checking protected contracts and compiled outputs with gilt or gilt-web.
---

# Change a verified program

Read the function's callers, `requires`, `ensures` and tests. Identify the
trusted contract file before editing. Keep it independent of the candidate.
Regenerating it from the candidate can hide a regression. If a requirement
conflicts with a protected contract, describe the conflict and request a
separate contract review.

## Native programs with runtime checks

Use `gilt runtime main.gilt --out NEW_DIRECTORY` for a standalone
`program { ... }` on Linux with GCC. Run `NEW_DIRECTORY/program`.
Without `--verify`, this command skips all source proofs, including
loop annotations. Runtime programs have no protected baseline or web backend.
Keep verified policies in separate files. The policy tools, formatter
and LSP currently accept only their existing dialects.

Use `let i = 0;` for mutable u64 values, `let a[16];` for zeroed fixed
arrays and `a[i] = i;` for assignment. Use `while i < 16 { ... }`,
`if condition { ... } else { ... }` and `assert(condition);`.
Comparisons produce 0 or 1. Arithmetic and indexing trap on invalid inputs.
Use `arg(1)` for an unsigned command argument, `arg_is(1, "text")` for
literal comparison and `lines(1) { ... }` to read the file named by
argument 1. Inside the reader, `length` excludes the final LF, `byte(i)`
reads one byte, `find(i, "text")` returns an offset or `length`, and
`emit;` copies the original line. `write(value);` and `print(value);`
accept numbers or printable ASCII literals without escapes. Only `print`
adds a newline. Test actual stdout and error exits independently.

## Prove numeric loops

Run `gilt runtime main.gilt --verify` with Z3. Append `--out NEW_DIRECTORY`
to compile after the proof passes. Use numeric `arg(1)`, `arg(2)` and so
on with literal positive indices. The proof assumes valid u64 arguments.
File operations and string arguments are outside this subset.

```gilt
program {
    let a[16];
    let i = 0;
    while i < 16
        invariant i <= 16;
        invariant forall j < i: a[j] == j;
        decreases 16 - i;
    {
        a[i] = i;
        i = i + 1;
    }
    assert(a[15] == 15);
}
```

Give each loop at least one invariant and one decreasing u64 measure.
State bounds before indexing. `forall j < limit` covers zero through
`limit - 1` and holds trivially for an empty range. Include facts about
every modified variable needed after the loop. The verifier checks entry,
one arbitrary iteration, strict decrease and exit. It checks the measure
after the final iteration too. Keep assertions independent of the body.
Never weaken an assertion to make a proof pass. An inconclusive solver
response blocks the verified build.

## Preview a body change

Use `.gilt` for new scalar programs. Existing `.proof` files use the same
syntax. Hash the exact revision you read. Supply one
expression per `--body`. For example, if `le` must return `x <= y`, run:

```sh
sha=$(sha256sum policy.gilt | cut -d' ' -f1)
gilt preview policy.gilt --function le --baseline trusted.json \
  --expect "$sha" --body 'x < y' --body 'x > y' --body 'x <= y' --prove
```

Preview leaves the files unchanged. On `stale-source`, read the new source
and reconsider the edit. The JSON lists affected callers and zero-based
attempts. Each attempt replaces the original body. Read its diagnostic byte
offsets in that candidate. The top-level `start` and `end` refer to the
original body.

Omit `--prove` for syntax, type and baseline checks. `proof-pending` means
the compiler skipped tests and proofs. With `--prove`, preview stops at the
first `verified` candidate. It keeps up to 16 failed inputs for this command.
`rejected-by-replay` means a previous input exposed a failure again. Only a
full proof against the baseline and passing tests can verify a candidate.
Apply the selected body, check its `candidate_sha256` and rerun `gilt prove`.

## Choose the check

- For `.gilt` or `.proof`, run `gilt prove FILE --baseline TRUSTED.json --json` with
  Z3. Without a trusted baseline, omit `--baseline` and report that the
  proof covers only the current contracts.
- Add `--modular` to `gilt prove` to check callers against callee contracts.
  The verifier can reuse unchanged queries within one session. If a callee
  fails, resolve it before interpreting a blocked caller.
- `gilt test FILE --json` enumerates at most 65,536 inputs per function
  and runs examples. Use `gilt prove` for larger domains. `gilt samples`
  runs examples alone. A passing safety check can still lack a functional
  guarantee. Check that the postconditions describe the requested behavior.
- For native validation, `gilt native-check FILE --out NEW_DIRECTORY`
  compares GCC output with the interpreter for supported finite inputs.
- `gilt build FILE --baseline TRUSTED.json --target both --out NEW_DIRECTORY`
  produces a native runner and a JavaScript module from the same source.
  Supply inputs that meet the native entry contract. The runner reads a
  decimal function index followed by whitespace-separated unsigned arguments.
  Malformed numbers, overflow and out-of-range arguments exit with code 4.
  Compare both artifacts
  with the interpreter on boundary cases. A faulty emitter can introduce
  the same mistake into JavaScript code and its runtime check.
- `gilt audit FILE` gives advisory examples of behavior permitted by simple
  `u8` contracts. Review intent before suggesting any contract change.
- For `.vts`, run `gilt-web build FILE TRUSTED.json NEW_OUTPUT.mjs`.
  Run the application's integration tests against the new module. The
  source proof excludes JavaScript callers and asynchronous scheduling.

## Repair a failure

Read the exit status and diagnostic code. Use the UTF-8 byte range in the
original gilt source. Web proof diagnostics can refer to generated
functions. Reproduce the counterexample, trace the failing expression and
add a regression test when possible. For example, `x + 1` can overflow at
`x = 255` for `u8`. Check the required boundary behavior before choosing a
fix. If a diagnostic includes `branch`, inspect both the guard and the
selected arm. Preserve the admitted inputs and guarantees.

Rerun the same check. Report the scope of the proof, executable tests and
any remaining unknowns. An `execution-limit` means the interpreter exhausted
its budget. A missing solver, timeout or inconclusive result
leaves the obligation open.
