---
title: Review an agent's change
description: Keep the reviewed requirements independent of a patch and check them against a Git commit.
---

Check whether an agent's patch still gives a $50 order free shipping.
Start in the root of the [checkout project](/gilt/guides/project/) with
a clean Git commit that passes `gilt verify`. You'll need Git, Z3 and
the [Rust reference compiler](/gilt/start/#install-gilt).

## Choose a trusted revision

Pin the compiler independently of the patch. If you followed the tutorial,
you already installed this revision. Otherwise, install it now:

```sh wrap
cargo install --locked \
  --git https://github.com/razzeee/gilt \
  --rev 46dc729775fccb0c85761bdba651ba9a13d3cb02 \
  --bin gilt gilt
```

Before any edits, check that `gilt` points to your trusted installation
outside the project. Save the project commit in the same shell:

```sh
compiler=$(command -v gilt)
echo "$compiler"
base=$(git rev-parse HEAD)
echo "$base"
git rev-parse "$base^{tree}"
git show "$base:gilt.json"
printf '\n'
git show "$base:contracts.json"
printf '\n'
git show "$base:expected.gilt"
```

Check that the manifest selects `contracts.json` and `expected.gilt`.
The snapshot must require `total >= 50`. The examples must expect
`false`, `true` and `true` for $49, $50 and $51 respectively.

Keep this value in your review shell. In CI, take the base commit from the
trusted review system and make sure the checkout includes that commit.
For example, on a GitHub pull request, use the base SHA from the event
and check out the full history with `fetch-depth: 0`.

## Give the agent a task

Run `gilt skills` for the compiler's bundled instructions. For a project
that includes the checkout rule, a repair request could read:

> Repair `free_shipping` so orders of $50 or more qualify. Keep the existing
> contracts and independent examples. Run `gilt verify` and report which
> input exposed the bug.

## Check the patch

Try three independent patches in the tutorial project. Each one starts
with the committed `src/main.gilt`. Leave the $60 test in that file and
keep the manifest, snapshot and independent examples unchanged.

### Reject a broken body

Remove the equals sign in the body only:

```diff
-    (total >= 50)
+    (total > 50)
```

Inspect the diff and run both checks against the saved commit:

```sh
git diff "$base" -- .
"$compiler" verify --trusted-ref "$base" --reviewed-comments "$base"
echo "$?"
```

`--trusted-ref` checks the manifest, protected contracts and selected
independent examples against the saved commit. `--reviewed-comments`
rejects new implementation notes and changes to attached documentation.
Review the wording of proposed documentation separately.

Check that `selected  trusted-tree` shows the second ID above, the Git
tree for the saved commit. The $60 test passes, but the $50 example and
the proof fail. Look for:

```text wrap
failed  trusted-example  src/main.gilt::exact_minimum
postcondition: postcondition of `free_shipping` does not hold
```

The proof reports `counterexample: {"total":50}`. Verification ends
with `verify: failed` and exit status `1`. Ask the agent to fix the
body. At $50 it returns `false` where the contract requires `true`.

### Reject a changed rule

Discard the previous practice edit. This command replaces the working
copy of `src/main.gilt`, so save any unrelated work first:

```sh
git restore --source="$base" -- src/main.gilt
```

This time remove the equals sign in both comparisons:

```diff
-    ensures (result == (total >= 50));
+    ensures (result == (total > 50));
 {
-    (total >= 50)
+    (total > 50)
```

Prove the file in isolation:

```sh
"$compiler" prove src/main.gilt
echo "$?"
```

The proof reports `free_shipping: verified` and exits with status `0`.
The function satisfies the new contract, and $60 still qualifies. This
command never reads the independent $50 example. Check the project:

```sh
git diff "$base" -- .
"$compiler" verify --trusted-ref "$base" --reviewed-comments "$base"
echo "$?"
```

Now `exact_minimum` fails with `expected true, got false`. The diagnostic
`error[contract-changed]` points to `ensures (result == (total > 50));`.
Verification ends with `verify: failed` and exit status `1`. Reject the
changed rule. It would let checkout charge shipping at $50.

### Accept a repair

Restore the reviewed file again:

```sh
git restore --source="$base" -- src/main.gilt
```

Try a repair that puts the minimum first and includes equality:

```diff
-    (total >= 50)
+    (50 <= total)
```

```sh
git diff "$base" -- .
"$compiler" verify --trusted-ref "$base" --reviewed-comments "$base"
echo "$?"
```

The diff changes only the body. All three trusted examples pass, and
`verified  function  src/main.gilt::free_shipping` confirms the proof
for every `u64` total. Accept this repair when you see `verify: passed`
and exit status `0` against the original commit.

If a requirement changes, review the new contract and examples separately
before accepting them as the next baseline. Regenerating a baseline from a
failing patch can hide the bug you asked the agent to fix.

## Review a search transition

For this example, switch to a checkout of the gilt repository.
Run `gilt induction examples/search-induction.gilt` with the production
compiler and Z3. Review changes to `initial`, `invariant` and `admitted`
separately from `step`. The command uses the predicates in the selected file.

Suppose `initial` selects only state `0`, the invariant permits `0`, `1`
and `2`, and all events are admitted. A faulty step returns `3` for
state `2` and `0` otherwise. Every history starting at `0` stays there.
Induction still fails at `2` because the invariant includes that state.
Check whether the requirement excludes `2` before narrowing the invariant.
The counterexample shows one transition. It supplies no history that reaches
`2` and says nothing about fairness or eventual completion.

## Decide whether to release a transfer

The standalone compiler rejects the `TransferResult` declaration. To check
that limit and compare the scalar eligibility, debit and credit results
against the same seven worked cases on both compilers, run:

```sh
cargo build --locked --bin gilt
python3 -m unittest scripts.test_self_host.SelfHost.test_transfer_policy_on_both_compilers
```

The test calls native, JavaScript and Wasm exports. Install Clang and
`wasm-ld` to include standalone Wasm. The artifact checkers run the
supplied bytes. They report the standalone
compiler as `not-run` because they do not compile the source.

Run this example in a trusted checkout on Linux x86-64 with Python 3, GCC,
Node and Z3. The reviewer selects the compiler, the transfer contract in
`scripts/transfer_policy.gilt`, the checkers and each `--require` list.
Keep those inputs outside the candidate's control.

```sh
compiler=$(command -v gilt)
source=examples/transfer_result.gilt
mkdir candidate
"$compiler" runtime "$source" --emit sharedlib --out candidate/native
"$compiler" runtime "$source" --emit module --out candidate/modules
```

Review the two `build.json` files in this trusted build. Save their digests
before handing off the artifacts. For an incoming release, retrieve those
saved digests from the reviewer. Computing new pins from incoming files
would let a replacement artifact supply its own evidence.

```sh
native=$(sha256sum candidate/native/build.json | cut -d' ' -f1)
modules=$(sha256sum candidate/modules/build.json | cut -d' ' -f1)
```

Require the source proof and sampled execution for all three targets:

```sh
python3 scripts/release_transfer.py --gilt "$compiler" --source "$source" \
  --input candidate --out release \
  --native-sha256 "$native" --modules-sha256 "$modules" \
  --require native=execution,source_proof \
  --require web=execution,source_proof \
  --require wasm=execution,source_proof
```

`published` (exit 0) means the new local directory contains the checked
`libprogram.so`, `program.mjs` and `program.wasm` bytes. Only listed targets
publish. The command uploads nothing. `blocked` (exit 1) leaves existing
outputs alone. Add `--json` for the report or `--jsonl` for one decision
per line. Each checker has a 15 second deadline by default. Try
`--timeout-ms 0` to see a blocked decision.

The proof checks the source against `reviewed_transfer` once. It trusts
gilt's translation and Z3. The samples call `gilt_v2_transfer` on native
and `transfer` on both modules. They trust the host, runtime and worked
examples. Run only trusted builds or use an isolated host. A passing sample
does not prove equivalence for all inputs. Requiring only `execution` skips
the source proof for that target.

The record ABI has no `translation_validation` check. `certificate_replay`
uses `gilt obligation` with `--baseline` and `--certificate` supplied to
the release command. The Boolean checker cannot replay the record transfer.
Requiring either check blocks publication. Omitted checks show `not-run`.
