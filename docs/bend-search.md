# Bend on the search controller

I ran [Bend 2.0.41](https://github.com/bendlang/bend/releases/tag/v2.0.41)
with Lean 4.34.0 for the [second checker](https://github.com/bendlang/bend/blob/v2.0.41/guide/GUIDE.md#laws-and-proofs).
Both initial and revised submissions passed `bend PROOF.bend --verdict` on the
first proposal. Each version matched 15,000 independent transition results in a
native Linux binary and in generated JavaScript under Node. This checks pure
policy code, without DOM events, HTTP or browser rendering.

| Search only | Seeded defects caught | Initial + revision input | Initial + revision output |
|---|---:|---:|---:|
| Bend | 24/24 | 5,063 | 732 |
| gilt-web | 24/24 | 4,747 | 555 |
| Verus | 24/24 | 4,730 | 575 |
| Blood | 22/24 | 4,872 | 645 |
| TypeScript | 22/24 | 5,028 | 1,258 |

The other rows use the [previous authoring trials](agent-authored-protection.md).
Bend used 322 and 410 output tokens, plus 30 and 9 reasoning tokens. Elapsed
times including the model request and public proof check were 47.74 and 11.35
seconds. One session per version cannot establish a speed or cost ranking.

## What the proof established

I restricted the trial to exact output equations and the reflexivity proof
`{==}`. The agent wrote identical expressions in the implementation and on
the expected side of each law. This protects the expressions once the laws
are frozen. The same misunderstanding in both files could pass. The independent
execution checks therefore matter. Bend used U32 for the byte-valued inputs.
The equations quantify over U32. The comparison corpus samples byte values.

I applied the 12 defect families to the submitted bodies in each version,
keeping the laws and proofs fixed. The previous comparison used canonical
bodies. Each Bend mutant produced wrong JavaScript results and failed the
gilt check. Failure means the submitted proof no longer worked. It does
not by itself distinguish a bug from a correct change needing a new proof.

For example, choosing the ticket when `kind == 0` is equivalent to choosing the
old epoch when `kind != 0` and swapping the branches. Both original Bend proofs
failed after this edit. In a separate follow-up I proved a
[Boolean case split](../benchmarks/bend/refactor.bend) and applied it to the
comparison. Both revised proofs passed with byte-identical laws, and the native
and JavaScript results still matched. Both prior Verus and gilt-web submissions
passed the same edit with unchanged contracts. My proof work is outside the
agent token counts. Bend supports richer proofs than the trial allowed.

`--verdict` checks the translated proof with a second kernel. Bend documents
the translation as unproved. Neither checker proves the native or JavaScript
compiler correct. I did not run the full-width financial tasks. The release
guide lists U32 and Nat, so a matched `u64` representation and overflow policy
would need separate validation.

## Reproduction

See the [runner](../scripts/bend_author.py), [freeze](../evidence/bend-author/freeze.json)
and [evidence](../evidence/bend-author/). Set `AUTHOR_WORK` to a scratch
directory containing the release under `bend/`, with a `clang` symlink to
`/usr/bin/clang-21` for the [native launcher](../benchmarks/bend/native).
Provide Lean on PATH or a built kernel via `BENDTT`. Run `controls` then
`trials` with a fresh evidence directory. A temporary filesystem quota
blocked profile creation before the first session. I redirected the session
scratch directory and retained the unused prompt under `preflight-no-session`.
The installed Bend 2.0.27 was unchanged.
