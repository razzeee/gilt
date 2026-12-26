# Papers to implement in gilt, part 5

## 1. Check each byte read against its buffer

[Liquid Types](https://ranjitjhala.github.io/static/liquid_types.pdf),
Patrick M. Rondon, Ming Kawaguchi and Ranjit Jhala, PLDI 2008.

**Published mechanism.** Section 2, example 4 requires `0 <= i < len(a)` for
`sub a i`. It shows how the inferred bounds on a helper's
index make the read in `arraymax` safe.

**gilt experiment.** Replace the [four scalar arguments and byte selection](../tests/bootstrap.rs#L65-L78)
with one immutable byte buffer. Start with a capacity of four and a logical
length in `0..=4` supplied by the host. Add `len(b)` and `b[i]` to the
[expression language](../src/syntax.rs#L5-L52). Use a checked interpreter
read. In the [symbolic encoder](../src/symbolic.rs#L105-L122), select among
four symbolic bytes and require `i < len(b)` for each evaluated unsigned
index, including reads in contracts. Keep the four steps unchanged to
isolate indexing. This needs no refinement inference or mutable storage.

**Decision test.** Prove `i < len(b) && whitespace(b[i])` safe and compare
the scanner with Rust on the [existing 80 cases](../tests/bootstrap.rs#L90-L108).
Reverse the operands or change `<` to `<=`. Both variants must fail proof
and trap in the interpreter at `i = len(b) = 0`, even with four allocated
bytes. This checks the logical bound. It leaves the host responsible for
providing valid storage.

## 2. Prove the scanner stops at the first non-whitespace byte

[Dafny: An Automatic Program Verifier for Functional Correctness](https://www.microsoft.com/en-us/research/wp-content/uploads/2016/12/krml203.pdf),
K. Rustan M. Leino, LPAR-16, 2010.

**Published mechanism.** Section 1.10 checks that a loop's termination
metric strictly decreases on every back edge. For a single integer metric,
its value before the step must also be nonnegative.

**gilt experiment.** Generalize the buffer to a symbolic byte array with a
`u64` length `n`. Try one cursor loop for the [Rust whitespace branch](../src/syntax.rs#L108-L115).
Start at `i = start <= n`. Advance by one while `i < n && whitespace(b[i])`.
Prove at entry and after an arbitrary step that `start <= i <= n` and every
byte in `[start, i)` is whitespace. Check the prefix with an arbitrary index
`k`, splitting the step into `k < i` and `k == i`. Prove the increment
cannot overflow and `n - i` decreases. At exit require the prefix property
and either `i == n` or a non-whitespace byte at `i`.

**Decision test.** Compare returned offsets with Rust on empty input,
nonzero starts and runs of 4, 5 and 256 spaces with and without a trailing
letter. A step that leaves `i` unchanged must fail the decrease check.
Returning `n` immediately satisfies the [old postconditions](../tests/bootstrap.rs#L75-L77)
but must fail the prefix check on `" x"` at start zero. The proposed proof
covers one scan. Tokenization and generated code still need separate checks.

**Local check.** I tried `return len` as the body of the current four-byte
fixture. Z3 accepted it under the two existing postconditions. The Rust
comparison still catches the error. I added these clauses in a temporary
copy and repeated both proofs:

```text
ensures result <= 0 || whitespace(a);
ensures result <= 1 || whitespace(b);
ensures result <= 2 || whitespace(c);
ensures result <= 3 || whitespace(d);
```

The four-step implementation passed. The shortcut failed with `len = 4`
and first byte `14`, which is not whitespace. Add this regression before
changing the language. The check concerns the test fixture. It found no
failure in the production Rust scanner.

## Reuse admission checks across body edits

[KLEE: Unassisted and Automatic Generation of High-Coverage Tests for Complex Systems Programs](https://www.usenix.org/legacy/event/osdi08/tech/full_papers/cadar/cadar.pdf),
Cristian Cadar, Daniel Dunbar and Dawson Engler, OSDI 2008.

Section 3.3 describes how KLEE separates independent constraints and caches
solver results. gilt has a simpler opportunity. The [inline encoder](../src/symbolic.rs#L430-L519)
includes definitions for the body and postconditions in the query asking
whether any input meets the preconditions. Those extra definitions change
the [cache key](../src/symbolic.rs#L564-L580).

**Local check.** With Z3 4.16.0, replacing `x <= y` with `!(x > y)` in
`fn le(x:u8,y:u8) -> bool ensures result == (x <= y); { x <= y }` changed
the saved admission query from 901 to 964 bytes. In a separate preview of
`<`, `>` and `<=`, the compiler reported five solver queries and zero cache
hits. Replay rejected `>` without a proof.

On [transfer](../examples/transfer.proof), adding zero to the debit
subtraction changed both the `debit` and `transfer_laws` admission queries.
The four original admission files totaled 63,135 bytes in inline mode and
1,536 bytes in modular mode. Both proofs passed. These sizes count saved
files. The [paired solver](../src/symbolic.rs#L595-L635) already sends the
common prefix once.

**Experiment.** End the inline admission prefix after encoding preconditions.
Put the remaining definitions on the violation side of the paired query.
Keep all concrete calls inside preconditions. Require an admission cache
hit for the final `<=` candidate and a fresh violation check. Change the
body of a helper used by `requires` so no input qualifies. The verifier
must reject the vacuous contract. Compare cold and repeated time, cache
bytes and solver starts. A cache hit alone need not save a process.

## Generate programs for both targets

[Finding and Understanding Bugs in C Compilers](https://users.cs.utah.edu/~regehr/papers/pldi11-preprint.pdf),
Xuejun Yang, Yang Chen, Eric Eide and John Regehr, PLDI 2011.

Section 2.1 describes Csmith's randomized differential testing. It generates
programs whose behavior permits meaningful comparisons across compilers.
gilt can use the [interpreter as a reference](../tests/unified.rs#L62-L119)
and require a source proof before executing generated programs.

**Local check.** For `c` in `1, 7, 128, 255`, I generated both expressions
below as `u8` functions. Each postcondition equated the result to the same
expression. `native-check` compared all 2,048 calls with the interpreter.
Both outputs of `gilt build --target both` matched the checked results.

```text
if x >= c { x - c } else { x % c }
if x < c { x + 1 } else { x / c }
```

This deterministic sample checks translation. Repeating an expression in
its contract cannot establish that it describes the intended policy.
Next, generate nested guards and helper calls with reproducible seeds.
Include a division by zero in an untaken branch. Inject eager evaluation
in one target and require a disagreement. Record the seed, input, source
and target for each failure. Count rejected programs separately.

## Isolate the edit that caused a failure

[Simplifying and Isolating Failure-Inducing Input](https://www.st.cs.uni-saarland.de/publications/files/zeller-tse-2002.pdf),
Andreas Zeller and Ralf Hildebrandt, IEEE Transactions on Software Engineering, 2002.

Section II describes `ddmin`. It removes parts of a failing input until
removing any one remaining part no longer reproduces the failure. It
distinguishes unresolved tests and makes no guarantee of a global minimum.

**Local check.** I tried all eight subsets of three changes to `x <= y`:
add zero to `x`, subtract zero from `y`, and replace `<=` with `<`.
All four variants with `<` failed the protected postcondition at `x = y = 0`.
The other four passed. This establishes the expected answer for a reducer.

**Experiment.** For a known passing base, let [preview](../src/preview.rs#L40-L140)
undo independent expression edits and [replay](../src/engine.rs#L346-L353)
the original input. Require the same function, clause and failure. Reject
an unrelated overflow as an explanation. Treat invalid edits and exhausted
budgets as unresolved. Cap replay attempts and report incomplete reductions.
Keep the baseline and tests fixed. Only a full protected proof can accept
a repair. Measure whether the explanation saves agent attempts separately
from the cost of producing it.
