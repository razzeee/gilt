---
title: Review an agent's change
description: Keep the reviewed requirements independent of a patch and check them against a Git commit.
---

An agent can make a broken function pass by changing what the function
promises. Preserve a reviewed copy of the requirement before work starts.

## Review a search transition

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

## Choose a trusted revision

Start with a committed [gilt project](/gilt/commands/) that passes
`gilt verify`. The single file in the [checkout guide](/gilt/start/) has no
project manifest or protected examples. In a project, review `gilt.json`,
the contract snapshots in `verify.contracts` and the test files listed under
`verify.examples`. Check that the examples include inputs on both sides
of each boundary.

In the project root, save the commit before the agent edits anything:

```sh
base=$(git rev-parse HEAD)
```

Keep this value in your review shell. In CI, take the base commit from the
trusted review system and make sure the checkout includes that commit.
For example, on a GitHub pull request, use the base SHA from the event
and check out the full history with `fetch-depth: 0`.

Pin the compiler separately. Set `compiler_rev` to a reviewed commit of
the gilt repository and install it with:

```sh wrap
cargo install --locked \
  --git https://github.com/razzeee/gilt \
  --rev "$compiler_rev" --bin gilt gilt
```

## Give the agent a task

Run `gilt skills` for the compiler's bundled instructions. For a project
that includes the checkout rule, a repair request could read:

> Repair `free_shipping` so orders of $50 or more qualify. Keep the existing
> contracts and independent examples. Run `gilt verify` and report which
> input exposed the bug.

## Check the patch

In the same review shell, use a trusted installation of gilt:

```sh
git diff "$base" -- .
gilt verify --trusted-ref "$base" --reviewed-comments "$base"
```

`--trusted-ref` checks the manifest, protected contracts and selected
independent examples against the saved commit. `--reviewed-comments`
rejects new implementation notes and changes to attached documentation.
Review the wording of proposed documentation separately.

If a requirement changes, review the new contract and examples separately
before accepting them as the next baseline. Regenerating a baseline from a
failing patch can hide the bug you asked the agent to fix.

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
