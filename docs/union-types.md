# Union types for gilt

## Current behavior

The [pure language](language.md#syntax-and-types) accepts `bool`, `u8` and
`u64`. It checks both branches of `if` and executes one. [Executable
arithmetic](language.md#execution-and-specification-arithmetic) checks every
intermediate result. Contracts use mathematical integers, but arguments to
checked functions must fit their declared types. The syntax below is a proposal.

## Proposed first step

Add two closed tagged unions, `Option<T>` and `Result<T, E>`. Each type
argument must be a scalar. Defer user declarations, generic functions,
nested unions and implicit conversions. The tradeoff is that callers must
still encode application-specific errors as scalars.

```text
fn successor(x: u8) -> Option<u8>
    ensures match result { None => x == 255, Some(y) => y == x + 1 };
{
    if x == 255 { None } else { Some(x + 1) }
}

fn quotient(x: u8, d: u8) -> Result<u8, u8>
    ensures match result { Ok(q) => d != 0 && q == x / d, Err(e) => d == 0 && e == 1 };
{
    if d == 0 { Err(1) } else { Ok(x / d) }
}

test division_by_zero {
    match quotient(7, 0) { Ok(q) => false, Err(e) => e == 1 }
}
```

Like [Rust enum variants](https://doc.rust-lang.org/reference/items/enumerations.html),
constructors identify the case independently of its payload. `Ok(1)` and
`Err(1)` must remain distinct. An untagged `u8 | u8` loses that distinction.
Even `u8 | u64` gives no unique case for the mathematical value `1`.
[TypeScript's structural rules](https://www.typescriptlang.org/docs/handbook/type-compatibility.html)
allow overlapping shapes. Its [narrowing examples](https://www.typescriptlang.org/docs/handbook/2/narrowing.html)
show how an optional property can survive both branches of a presence test.
A required tag avoids any need to infer a case from the value or shape.

Require an expected union type at construction, such as a function return
or parameter type. It fixes the payload width, including for literals.
Reject ambiguous constructors. In contracts, check the final payload against
that width at construction and retain mathematical arithmetic inside it.

Evaluate the `match` input once. Require each constructor exactly once,
with a fresh arm-local name for each payload. Check all arms against the
same result type and execute only the selected arm. Report missing, repeated
and foreign cases even under restrictive preconditions. With no guards,
wildcards or nested patterns, a set of seen constructors suffices for
[exhaustiveness and reachability](https://rustc-dev-guide.rust-lang.org/pat-exhaustive-checking.html).
Allow payload access only through `match`. Defer whole-union operators.

## Verification

Use one [SMT datatype](https://microsoft.github.io/z3guide/docs/theories/Datatypes/)
per concrete union type, with distinct names for constructors and selectors.
Use `Int` for unsigned payloads and `Bool` for booleans. For `Option<u8>`,
constrain each input `v` by `isSome(v) implies 0 <= value(v) <= 255`.
Generate the corresponding predicate for each numeric case of `Result`.
Check constructed payload bounds as safety obligations. Assuming them could
hide a failing construction.

Z3 leaves a selector on the wrong case underspecified. Branch on the
constructor tester, bind its selector inside that arm and guard the arm's
safety obligations with the same tester. Charge input evaluation to the
enclosing path. Otherwise `quotient(7, 0)` could demand a safe division.
Keep [both proof queries and interpreter replay](language.md#symbolic).
Decode the tag and only its active payload. Reject unsupported verification
modes explicitly until they enforce the same domain rules.

## Proposed representations

| Target | Representation and cost |
| --- | --- |
| Native C | Pass a tag and a union of scalar payloads by value, as in [Rust's C layout](https://doc.rust-lang.org/reference/type-layout.html). Read only the active member. Alignment can add padding. Measure size on each target. |
| JavaScript | Keep the tag and payload in separate locals for an immediate match. Return `[tag, payload]` across module boundaries at the cost of an array. Keep [gilt's integer ABI](../src/web.rs#L131-L141) for payloads. [BigInt](https://tc39.es/ecma262/multipage/ecmascript-data-types-and-values.html#sec-ecmascript-language-types-bigint-type) covers the full `u64` range. |
| WebAssembly | Use an `i32` tag and one payload slot as parameters or [multiple results](https://webassembly.github.io/spec/core/syntax/types.html). Use `i64` if either case needs it, otherwise `i32`. Zero-extend narrower values. This needs no linear memory but changes the [scalar calling convention](../skills/gilt/SKILL.md#L239-L242). |

Use tag 0 for `None` or `Ok` and 1 for `Some` or `Err`. Encode an empty
slot as zero. Validate external tags and payloads before narrowing. A `u64`
sentinel would lose a valid value: `Option<u64>` has 2^64 + 1 inhabitants.

## What the scalar experiment established

The [fixture](../tests/fixtures/tagged.gilt) computes the tag and payload
in separate scalar functions. The [target test](../tests/tagged.rs) compares
native, JavaScript and Wasm results with Rust's checked arithmetic for all
256 byte successors and 65,536 dividend and divisor pairs. All agreed.
Changing only the error tag produced a counterexample at divisor zero.

This tests the case distinctions and arithmetic. It leaves construction,
exhaustive matching, layout and call costs open. The compiler still accepts
only scalar values in these functions.

## Acceptance criteria

- Reject missing and duplicate arms, escaped bindings and `Some(256)` in
  an unreachable `Option<u8>` branch. Preserve existing scalar programs,
  including identifiers that coincide with proposed syntax.
- Count cases by addition. Enumerate 257 inputs for `Option<u8>` and 512
  for `Result<u8, u8>`. Apply the [65,536 limit](language.md#exhaustive)
  before preconditions, so two `Option<u8>` inputs exceed it.
- Cross-check enumeration and proof on both examples. Swap `Err(1)` for
  `Ok(1)` without changing the contract. Require a replayable failure at
  `d == 0`. Reject a [trusted baseline](language.md#contract-baselines)
  mismatch if only the error type changes.
- Compare each emitted target with an independent table of expected tags
  and payloads for all byte inputs and `u64` boundaries. Include `None`,
  `Some(0)`, equal payloads under opposite tags and invalid external tags.
  Measure allocations and call costs against scalar controls before claiming
  a performance benefit.
