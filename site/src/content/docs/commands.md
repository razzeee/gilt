---
title: Project commands
description: Choose a gilt project command and interpret its output in a terminal or CI.
---

## Find a command by task

- [Check types or enumerate every input](#choose-type-checking-or-exhaustive-checking)
- [Prove contracts without running examples](#prove-contracts-without-running-examples)
- [Verify a change against a reviewed revision](#verify-against-a-reviewed-revision)
- [Choose a build target for your program](#choose-a-build-target)
- [Set up the language server in Neovim](#verify-an-edit-in-neovim)
- [Read verification results in continuous integration](#read-results-in-ci)

For syntax and type rules, see the [language reference](https://github.com/razzeee/gilt/blob/main/docs/language.md).

## Run project commands

Run these commands in a project created with `gilt init DIRECTORY`.
The nearest `gilt.json` up to the Git root defines the project.

| Command | What it does |
| --- | --- |
| `gilt check` | Checks types without proving contracts. |
| `gilt test` | Runs tests in project sources. Use `gilt --cli-version 2 test` to include `verify.examples`. |
| `gilt fmt --diff` | Previews formatting changes. Use `gilt fmt` to write them. |
| `gilt lint --deny-warnings` | Fails on contract warnings. |
| `gilt verify` | Checks formatting, types, lint, examples and proofs. |
| `gilt bench` | Times named benchmark cases with the interpreter by default. |
| `gilt doc` | Prints module and function documentation. |
| `gilt skills` | Prints the agent guide bundled with this compiler. |

## Check source paths

Use `.gilt` for every source. To see how gilt handles an old filename,
run these commands in a new directory:

```sh
gilt init demo
cd demo
echo 'fn broken(x: u8) -> u8 ensures result == x; { 0 }' > src/broken.proof
gilt check src/broken.proof
gilt check --jsonl
```

Both checks exit with a nonzero status, identify `src/broken.proof` and
tell you to rename it to `.gilt`. Project discovery stops before reporting
any results for `src/main.gilt`. The same error applies if the old file
is the only source.

```sh
mv src/broken.proof src/broken.gilt
gilt check
gilt check src/broken.gilt
```

The project type check passes. The file check finds a contract violation:
for `x = 1`, the function returns `0`. If `gilt.json` names the file
directly, update its path. Keep the `verify.proof` policy unchanged.

## Format integer types

Save `fn echo(byte: uint8) -> byte { byte }` as `echo.gilt`. Run
`gilt check echo.gilt` with the production compiler to check all 256 inputs.
Run `gilt fmt echo.gilt` with either compiler to get `fn echo(byte: u8) -> u8`.
The parameter keeps its name. The formatter also writes `uint64` as `u64`. Use `bool`
for Boolean types.

## Match inventory errors

Save this example as `inventory.gilt`:

```gilt
enum InventoryError { Missing, Underflow(u8), Overflow(u8) }

fn code(error: InventoryError) -> u8 {
    match error { Missing => 0, Underflow(n) => 1, Overflow(n) => 2 }
}

test distinct { code(Underflow(7)) != code(Overflow(7)) }
```

Run `gilt samples inventory.gilt` to check that the cases keep their
identity when their payloads are equal. Add `Locked` to the enum and
run the command again. The diagnostic names the missing arm.

Remove `Locked`, insert this block before `fn code` and rerun
`gilt samples inventory.gilt`:

```gilt
record Item { count: u8 }
fn reply(x: Result<Item, InventoryError>) -> Option<Result<Item, InventoryError>> {
    Some(x)
}
test preserved { reply(Err(Underflow(7))) == Some(Err(Underflow(7))) }
```

This checks that the nested result preserves the error case and its value.
The [native runtime library](#return-records-to-c) and
[web modules](#web-value-abi) support nested values. With a standalone
stage, run `stage/gilt-driver samples inventory.gilt` to check both
examples and `stage/gilt-driver fmt inventory.gilt` to format the file.

With Z3 installed, run `stage/gilt-driver baseline inventory.gilt --out
review.json`. Review the signatures and nested layouts. Keep that file
unchanged and run `stage/gilt-driver prove inventory.gilt --baseline
review.json` after editing a function body. Swapping `Underflow` and
`Overflow` in the declaration fails the layout check. The JSON snapshot
excludes tests. Use a separate reviewed source file as the baseline to
protect their expected results.

To try a generic lookup, save this as `lookup.gilt`:

```gilt
record Entry<T> { key: u8, value: T }
enum Lookup<T> { Found(T), Missing }
fn lookup<T>(entry: Entry<T>, key: u8) -> Lookup<T> {
    if entry.key == key { Found(entry.value) } else { Missing }
}
test zero { lookup<u8>(Entry<u8> { key: 1, value: 0 }, 1) == Found(0) }
test absent { lookup<u8>(Entry<u8> { key: 1, value: 0 }, 2) == Missing }
```

Run `gilt samples lookup.gilt`. The tests distinguish a stored zero from
a missing key. Remove `<u8>` from a call to see where gilt requires an
explicit type argument.

Run `GILT_SPECIALIZATION_LIMIT=3 gilt samples lookup.gilt`. Both calls
share `lookup<u8>`, `Entry<u8>` and `Lookup<u8>`. Lower the limit to `2`
to see which expansion requests the third instance. The limit applies
separately to concrete uses and generic declaration checks. The compiler
allows up to 256 instances in total.

## Choose type checking or exhaustive checking

Run these commands in the project created by `gilt init`:

```sh
gilt --cli-version 2 check src/main.gilt
gilt --cli-version 2 check --json
gilt exhaustive src/main.gilt
gilt exhaustive --jsonl
```

The first two commands check types in one file and in the whole project.
Read the `scope`, `policy` and `source` rows to see what gilt selected.
Passing a source subdirectory restricts the selection to that directory.

To keep the enumeration that `gilt check src/main.gilt` performs by
default, switch to `gilt exhaustive src/main.gilt`. The last command
applies that check to each project source. Neither operation runs examples
or compares against a reviewed baseline.

`exhaustive` checks each function under its declared preconditions.
The limit is 65,536 possible inputs per function before preconditions
filter them. A larger domain leaves the check incomplete with exit 3.
The original file command keeps its JSON v1 report and exit codes.

Save this function as `packet.gilt` and run `gilt exhaustive packet.gilt`:

```gilt
fn packet(length: u16) -> bool
    ensures result == (length <= 1500);
{
    length <= 1500
}
```

The check covers every length from 0 through 65535. Adding a `bool` input
doubles the domain and exceeds the limit. Both compilers accept
`uint16` and format it as `u16` unless a record or enum has that name.
Production native C, LLVM and direct Linux x86-64 builds support both
`u16` and `u32` in scalar functions.
The production JavaScript backend supports all integer widths and checked
conversions.

To shift a signed byte into the unsigned range, save this as `offset.gilt`:

```gilt
fn offset(x: i8) -> u8
    ensures result == convert<u8>(x + 128);
{
    convert<u8>(convert<i16>(x) + 128)
}
```

Run `gilt check offset.gilt` to check all 256 inputs. The body widens `x`
before adding 128. The contract computes the sum as a mathematical integer
and checks that it fits in a byte. The endpoints map to 0 and 255.

To return a byte when the length fits, try this version with both
`gilt exhaustive packet.gilt` and `gilt prove packet.gilt`:

```gilt
fn packet(length: u16) -> Option<u8>
    ensures match result { None => (length > 255), Some(byte) => (byte == length) };
{
    if (length <= 255) { Some(convert<u8>(length)) } else { None }
}
```

Both checks cover all 65,536 inputs. To run the compiled policy with GCC
and Z3 installed, review the contract and run:

```sh
gilt baseline packet.gilt --out reviewed.json
gilt build packet.gilt --baseline reviewed.json --target native --backend c --out app
printf '0 0\n0 255\n0 256\n0 65535\n' | ./app/program
```

The first number selects function zero. The replies are `1 0`, `1 255`,
`0 0` and `0 0`, one per line. A leading `1` means `Some`. A leading `0`
means `None`. EOF between calls succeeds. A missing length, a malformed
decimal or a length outside 0 through 65535 stops the program with status 4.

To call the same policy from JavaScript, use a `Number` for signed and
unsigned integers through 32 bits and a `BigInt` for 64-bit integers.
The module uses `BigInt` for intermediate arithmetic.

```sh
gilt build packet.gilt --baseline reviewed.json --target web --out web
node --input-type=module <<'JS'
import assert from 'node:assert/strict';
import {packet} from './web/program.mjs';
assert.deepEqual(packet(255), [1, 255]);
assert.deepEqual(packet(256), [0, 0n]);
assert.throws(() => packet(1.5), TypeError);
assert.throws(() => packet(255n), TypeError);
JS
```

Replace the body with
`{ Some(convert<u8>(length)) }` and run the checks again. Each reports
`conversion-range` at the conversion for a length above 255.

Replace the function with this one and run `gilt prove packet.gilt`:

```gilt
fn packet(length: u16) -> u16
    ensures length + 1 <= 65536;
    ensures result == if length == 65535 { length } else { length + 1 };
{
    if length == 65535 { length } else { length + 1 }
}
```

The proof checks every length. The contract can compute 65536, and the
body skips the increment at 65535. Replace the body with `{ length + 1 }`
and run the proof again. It reports overflow at `length = 65535`.

For a 32-bit field, save this as `field.gilt`:

```gilt
fn field(x: uint32) -> u32
    ensures result == x;
{
    if x == 0 { 0 } else { x }
}

test maximum { field(4294967295) == 4294967295 }
```

`gilt samples field.gilt` checks the maximum. `gilt prove field.gilt`
checks the contract for every `u32` value. `uint32` names the same type.
`gilt check field.gilt` reports the exhaustive check as inconclusive
because even one `u32` input exceeds the limit.

Save this signed temperature adjustment as `adjust.gilt` and run
`gilt exhaustive adjust.gilt` with the production compiler:

```gilt
fn adjust(reading: i8, delta: i8) -> i8
    requires reading + delta >= -128 && reading + delta <= 127;
    ensures result == reading + delta;
{
    reading + delta
}
```

The check considers all 65,536 pairs and verifies the 49,152 whose sum
fits `i8`. Run `gilt prove adjust.gilt` to prove that the guard admits
inputs and that every admitted sum fits `i8`. Remove the lower bound and
run `gilt exhaustive adjust.gilt` again. The first failure is -128 plus
-128. The contract can compute -256, but the body overflows on that pair.
`int8` names the same type as `i8`. Restore both bounds and save a reviewed
copy as `reviewed.gilt`. Build and run the adjustment with native C:

```sh
gilt build adjust.gilt --baseline reviewed.gilt --backend c --out app
printf '0 -128 1\n' | app/program
```

The program prints `-127`. On Linux x86-64, use `--emit sharedlib --out lib`
in place of `--out app` to call `gilt_c_v1_adjust` through `lib/program.h`.
Pass both readings as `int64_t` and an `int64_t *` for the result. Check
that the sum fits `i8` before calling and read the result only on status 0.

One `i16` input also fits the exhaustive limit. For `i32` or `i64` inputs,
use `gilt prove`. Save this example as `flip.gilt`:

```gilt
fn flip(x: int64) -> i64
    ensures result == (if x == -9223372036854775808 { x } else { -x });
{
    if x == -9223372036854775808 { x } else { -x }
}
```

`gilt prove flip.gilt` checks that the function preserves the minimum and
negates every other input safely. Replace the body with `{ -x }` and run
the proof again to see the overflow at -9223372036854775808.

## Convert a reading

Save this as `convert.gilt` and run `gilt samples convert.gilt`:

```gilt
fn whole(x: f64) -> i8 { convert<i8>(x) }
fn narrow(x: f64) -> f32 { convert<f32>(x) }
test limits { whole(-128.75) == -128 && narrow(16777217.0) == 16777216.0 }
```

The first call truncates toward zero before checking the `i8` range.
The second rounds a halfway value to the even neighbor. Try `-129.0` or
`1e100` in the respective calls to see `conversion-range`. These examples
check only the given inputs.

To check every input, save this as `byte.gilt` and run `gilt prove byte.gilt`:

```gilt
fn whole(x: f64) -> i8 {
    if x.is_finite && x > -129.0 && x < 128.0 {
        convert<i8>(x)
    } else {
        0
    }
}
```

The proof checks that every input reaching the conversion fits after
truncation. Change `< 128.0` to `<= 128.0` to see the failing input
`0x4060000000000000`. Proofs, native C, JavaScript and Wasm support
conversions from `f32` or `f64` to `i8` or `u8` in function bodies.
For `u8`, use `x > -1.0 && x < 256.0`.

## Check double-precision rounding

Save this as `double.gilt` and run `gilt samples double.gilt`:

```gilt
fn increment(x: float64) -> f64 { x + 1.0 }
test exact { increment(16777216.0) == 16777217.0 }
test halfway { increment(9007199254740992.0) == 9007199254740992.0 }
```

Binary64 represents the first sum exactly. The second sum lies halfway
between two representable values and rounds down to the even neighbor.
`gilt fmt` shortens `float64` to `f64`. Mixing `f32` and `f64` in a sum
is a type error.

Save this as `threshold64.gilt` and run `gilt prove threshold64.gilt --json`:

```gilt
fn crosses(x: f64) -> bool
    ensures result == (x.is_finite && x > 9007199254740992.0);
{
    x.is_finite && x + 1.0 > 9007199254740992.0
}
```

The proof checks that adding one leaves the decision unchanged for every
binary64 input. Change `1.0` to `2.0` and run the proof again. The input
`{"type":"f64","bits":"0x4340000000000000"}` is exactly the threshold.
Adding two takes it above the threshold.

## Check single-precision rounding

Save this as `reading.gilt` and run `gilt samples reading.gilt`:

```gilt
fn read(x: f32) -> f32 { x }
test halfway { read(16777217.0) == 16777216.0 }
test next { read(1.6777218e7) == 16777218.0 }
test rounded_sum { read(16777216.0) + 1.0 - 16777216.0 == 0.0 }
test missing { (read(0.0) / 0.0).is_nan }
```

The first input lies halfway between two binary32 values and rounds to
the even neighbor. The second input is exactly representable. The sum
rounds back to `16777216.0` before subtraction. The last test checks that
zero divided by zero produces NaN. Use `x.is_finite` to reject both NaN
and infinity before comparing a reading. `gilt fmt` shortens `float32`
to `f32`. `gilt check` cannot enumerate every `f32` input.

Save this as `threshold.gilt` and run `gilt prove threshold.gilt --json`:

```gilt
fn crosses(x: f32) -> bool
    ensures result == (x.is_finite && x > 16777216.0);
{
    x.is_finite && x + 1.0 > 16777216.0
}
```

The proof checks every binary32 input. At the threshold, adding one
rounds back to `16777216.0`. Remove `x.is_finite &&` in the body and
run the same command. Positive infinity now passes the threshold. The
counterexample identifies it as `{"type":"f32","bits":"0x7f800000"}`.

Restore the finite guard. With the installed stage, keep a reviewed copy
before editing the body:

```sh
cp threshold.gilt reviewed.gilt
gilt prove threshold.gilt --baseline reviewed.gilt
gilt build threshold.gilt --baseline reviewed.gilt --target native --backend c --out sensor
printf '0 1266679808\n0 1266679809\n0 2139095040\n' | sensor/program
```

The native program reads a function number and the unsigned decimal
encoding of the binary32 bits. These records select function zero with
the threshold, its next larger neighbor and positive infinity. The program
prints `0`, `1` and `0` on separate lines. The installed stage supports
`is_finite`, `+` and `>` with whole decimal literals through `16777216.0`
for this policy. Use the same `reviewed.gilt` to check a changed body.

For binary64, change `f32` to `f64` and both thresholds to `9007199254740992.0`.
Adding one still rounds back to the threshold. The installed stage also
supports checked conversions in function bodies. Save this as `reading.gilt`:

```gilt
fn sample(x: f64) -> u8 {
    if x.is_finite && x > -1.0 && 256.0 > x { convert<u8>(x) } else { 0 }
}
```

```sh
cp reading.gilt reading-reviewed.gilt
gilt build reading.gilt --baseline reading-reviewed.gilt --target native --backend c --out reading
printf '0 4643211215818981375\n0 4643211215818981376\n' | reading/program
```

The first input is the binary64 value just below 256. It truncates to 255.
The second is 256, so the guard returns 0. Change the upper bound to `257.0`
and prove against the same reviewed copy to see a failing input in hex.
Use `convert<f32>` and `convert<f64>` to change precision. Both preserve
negative zero. Narrowing fails if a finite value would round to infinity.

With the production compiler, review the contract before building:

```sh
gilt baseline threshold.gilt --out threshold.json
gilt build threshold.gilt --baseline threshold.json --backend c --out app
printf '%s\n' '0 {"type":"f32","bits":"0x4b800000"}' \
  '0 {"type":"f32","bits":"0x4b800001"}' | app/program
```

Function `0` returns `0` at the threshold and `1` at the next larger
binary32 value. The native runner uses compact JSON for floating-point
arguments and results. Write eight lowercase hex digits for `f32` and
sixteen for `f64`. This preserves negative zero and both infinities.
Compare NaNs by classification.

Build the Wasm module with the same baseline. The Node host checks the
threshold and the next larger binary32 value. Positive infinity fails
the finite guard.

```sh
gilt build threshold.gilt --baseline threshold.json --target wasm --out out
node --input-type=module <<'JS'
import { readFileSync } from 'node:fs';
const { instance } = await WebAssembly.instantiate(readFileSync('out/program.wasm'));
const { crosses } = instance.exports;
console.log(crosses(16777216), crosses(16777218), crosses(Infinity));
JS
```

The host prints `0 1 0`. Wasm uses `f32` and `f64` for readings and
returns an `i32` for a boolean decision.

Build the same policy for JavaScript with the reviewed contract:

```sh
gilt build threshold.gilt --baseline threshold.json --target web --out browser
node --input-type=module -e 'import {crosses} from "./browser/program.mjs"; console.log(crosses(16777216), crosses(16777218))'
```

The module prints `false true`. JavaScript callers pass `Number` values
for both precisions. Use `Math.fround` before passing an `f32` reading
that needs rounding. The module rejects an inexact `f32` argument and
checks the host's rounding behavior when imported.

## Run Unicode examples

Save this as `label.gilt` and run `gilt samples label.gilt`:

```gilt
fn label(string: string, show: bool) -> string
    ensures result == if show { string } else { "" };
{
    if show { string } else { "" }
}

test visible { label("温度\t😀", true) == "温度\t\u{1F600}" }
test hidden { label("λ", false) == "" }
test joined { ("x😀" + "é").slice(1, 2) == "😀é" }
test terminal { "😀é".slice(2, 0) == "" }
test size {
    label("😀\0", true).scalar_count == 2 && label("😀\0", true).utf8_bytes == 5
}
```

Each call checks the postcondition on the supplied input. The emoji takes
one Unicode scalar and four UTF-8 bytes. The zero adds one to both counts.
The joined label starts with `x`. The slice skips it and keeps the next
two scalars. A slice at the end can take zero scalars.
`gilt exhaustive label.gilt` exits with status 3 because the set of possible
strings is unbounded. It reports `verification-limit` and admits no inputs.

To copy a label through Wasm, save `fn copy(s: string) -> string { s }`
as `copy.gilt`. Review the baseline before building.

```sh
gilt baseline copy.gilt --out copy.json
cat copy.json
gilt build copy.gilt --baseline copy.json --target wasm --out wasm
node --input-type=module <<'JS'
import {readFileSync} from 'node:fs';
const {instance} = await WebAssembly.instantiate(readFileSync('wasm/program.wasm'));
const {memory, copy, gilt_release} = instance.exports;
const input = new Uint8Array(memory.buffer, 0, 1048576);
const bytes = new TextEncoder().encode('😀');
input.set(bytes);
const [offset, length] = copy(0, bytes.length);
input.fill(0);
console.log(new TextDecoder().decode(new Uint8Array(memory.buffer, offset, length)));
gilt_release(offset);
JS
```

This prints `😀` after clearing the input. The module borrows the first
1 MiB for input and returns a separate copy. Release each result once.

Save this function as `clip.gilt` and run `gilt prove clip.gilt --json`.

```gilt
fn clip(s: string, start: u64, n: u64) -> string
    requires s.utf8_bytes <= 32 && start + n <= s.scalar_count;
    ensures result.scalar_count == n && result.utf8_bytes <= 32;
{ s.slice(start, n) }
```

The proof checks that the slice fits and takes at most 32 bytes. Replacing
`s.scalar_count` in the guard with `s.utf8_bytes` admits invalid ranges.
For example, `"😀"` has four bytes but only one scalar. The verifier
replays a failing input and reports the slice's source range. Proof does
not guarantee host memory or the interpreter's allocation budget. Use
`gilt samples` for comparisons of string contents.

On Linux x86-64, save the reviewed `clip` function as `reviewed.gilt`.
Build a shared library and run this caller:

```sh
gilt baseline reviewed.gilt --out trusted.json
gilt build clip.gilt --baseline trusted.json --backend c --emit sharedlib --out lib
cat > caller.c <<'EOF'
#include "lib/program.h"
#include <string.h>
int main(void) {
    const uint8_t input[] = {'x', 0, 0xf0, 0x9f, 0x98, 0x80};
    gilt_utf8 result = {0};
    int status = gilt_c_v1_clip((gilt_utf8){input, sizeof input}, 1, 2, &result);
    if (status) return status;
    int wrong = result.len != 5 || memcmp(result.data, input + 1, 5);
    gilt_utf8_release(&result);
    return wrong;
}
EOF
gcc caller.c -Llib -lprogram -Wl,-rpath,'$ORIGIN/lib' -o caller
./caller
```

Exit status 0 confirms that two scalars, a zero and an emoji, survived as
five bytes. Keep the input readable during the call. The library cannot
verify that the pointer spans the declared length. Release each successful
string result before reusing its slot. Malformed UTF-8 returns 1. Allocation
failure or exceeding the 1 MiB call budget returns 2. Invalid slices return
3. Failures leave the result untouched.

Review the baseline before building the JavaScript module:

```sh
gilt baseline clip.gilt --out clip.json
cat clip.json
gilt build clip.gilt --baseline clip.json --target web --out app
node --input-type=module -e 'import {clip} from "./app/program.mjs"; console.log(clip("😀abc", 1n, 2n))'
```

This prints `ab`. The emoji occupies one scalar and two UTF-16 code units.
Pass both the start and the count as `BigInt`. A lone surrogate in a
JavaScript argument raises `TypeError`. Each call can produce up to 1 MiB
of UTF-8 across all slices and concatenations, including nested calls.
Exceeding that limit raises `RangeError` and returns no result.

## Verify against a reviewed revision

Start in an empty directory with Git configured. Review the generated
contract and independent examples before committing them.

```sh
git init
gilt init
touch tests/.gitkeep
git add gilt.json contracts.json expected.gilt src/main.gilt tests/.gitkeep
git commit -m "Require matches_byte to accept only seven"
base=$(git rev-parse HEAD)
gilt --cli-version 2 verify --trusted-ref "$base" src/main.gilt
gilt --cli-version 2 verify --trusted-ref "$base" --jsonl
```

Keep `base` outside the candidate's control. The first review covers one
file. The second covers the project. Both should pass with one source
example and three independent examples. Each selected file needs both kinds.
The `protected` policy checks formatting, types, configured lint rules,
examples, exact contract agreement and symbolic proofs. The manifest,
contract snapshots and selected independent examples must match the Git tree.
Both review policies resolve each call and check the types used inside
contract helpers against the reviewed source, even for older snapshots.
If a file defines `invariant`, gilt also checks the initial states and
the candidate `step` by induction. Changes to `initial`, `invariant`,
`admitted` or their helpers require review. Other files report induction
as skipped.

To try an equivalent rewrite, change `x == 7` to `7 == x` in the
`ensures` clause. Exact review rejects it. To allow compatible changes, run:

```sh
gilt --cli-version 2 verify --trusted-ref "$base" --allow-compatible
```

gilt checks the source at `base` against its snapshot and resolves each
revision separately. A changed promise must still admit every old input
and allow only previously permitted results on those inputs. Look for
`equivalent` or `compatible` in the comparison rows. Changes to signatures
or definitions used by contracts require review. A signature includes
the field order, case tags and concrete type arguments of nested types.
For example, swapping two `u64` balance fields in `TransferResult` requires
review even if every caller reads the fields by name. Both policies show
the first changed field and name direct callers in the candidate source.
Missing definitions and inconclusive comparisons block approval.
gilt still proves the candidate
and its callers and leaves the snapshot unchanged.

Read `scope` and `source` before relying on a passing result. Review skips
exhaustive enumeration and bounded exploration. A passing source proof
still relies on Z3. To require executable validation for the example on
Linux x86-64, run:

```sh
gilt --cli-version 2 verify --trusted-ref "$base" --out checked \
  --backend direct --require-translation-validation
```

For one Boolean function without calls, you can require certificate replay
with `--out checked --target web --require-replay proof.json`. Generate the
certificate against the selected contract entry serialized as compact JSON
with sorted keys and no trailing newline. Both options require exact review.
Without them, gilt reports the checks as skipped. Check `trusted_tree` and
`source_sha256` on the artifact against the `reviewed-source` row. gilt
withholds the output directory if the source changes or a required check fails.

## Prove contracts without running examples

```sh
gilt --cli-version 2 prove src/main.gilt
gilt --cli-version 2 prove --jsonl
```

The first command checks one file. The second checks every project source.
For each function, `non_vacuity: sat` means at least one input satisfies
the preconditions. `counterexample_query: unsat` means Z3 found no possible
safety or contract violation. The proof uses the contracts in the selected
sources and skips baseline comparison and examples.

Exit 1 indicates a failure. For a replayed violation, inspect the diagnostic
for the expression and input. Unsupported obligations, solver errors,
timeouts and unknown answers leave the proof incomplete with exit 3.

## Run examples without enumeration

In the project created by `gilt init`, try:

```sh
gilt --cli-version 2 test src/main.gilt
gilt --cli-version 2 test --json
gilt --cli-version 2 test --exact expected.gilt::exact --jsonl
```

The first command runs `seven` and the three independent examples mapped
to `src/main.gilt` in `verify.examples`. The second selects the whole
project. The third runs one independent example. Use `--filter TEXT` to
match part of a test ID. Each run reports the IDs and separate counts of
selected, failed and filtered examples for each group. A passing run
establishes only that the selected examples passed.

Independent files accept only named tests. They can construct records
declared by the selected source. For example, save this as `expected.gilt`
outside the project and run `gilt --cli-version 2 test examples/transfer_result.gilt --examples expected.gilt`:

```gilt
test expected {
    transfer(100, 20, 30, true) == TransferResult { sender: 70, recipient: 50, accepted: true }
}
```

If a call fails inside a function, inspect both the failing expression
in the source and the `example-call` location in the test.

For a single file without a mapping, supply `--examples FILE` to run a
separate file of named tests. Version 2 reads working files and skips
baseline checks. Use `verify` for a protected review.

Keep `gilt test src/main.gilt` to enumerate inputs and run source tests
with the legacy file command. To enumerate before running both groups:

```sh
gilt exhaustive src/main.gilt && gilt --cli-version 2 test src/main.gilt
```

## Identify what a build checked

Run this in a fresh `gilt init` project with the Cargo compiler and Z3:

```sh
gilt --cli-version 2 build --target web --out app --json
sha256sum app/src/main.gilt/program.mjs
```

Compare the digest with the `artifact` row for `src/main.gilt`. The module
exports `matches_byte`. The build checks the source examples and proves the
source contract against the project baseline. It skips certificate replay
and executable validation. The digest identifies the module, but the proof
alone cannot tell you whether the JavaScript implements the contract.

For one file, supply its own reviewed baseline with `--baseline FILE`.
The output directory must be new. Project builds put each source's outputs
under its relative path and publish them together after all checks pass.
Use `--jsonl` to stream results. A single source can require a Boolean
certificate with `--require-replay FILE`. For supported Linux x86-64 native
executables, use `--backend direct` or `--backend llvm` with
`--require-translation-validation`. Unsupported checks block publication.

## Verify an edit in Neovim

Start `gilt lsp` over standard input and output for `.gilt` files.
Opening or editing a file checks syntax and types. Only
an explicit `gilt/verify` request starts a proof. If your client only
supports standard LSP requests, save the file and run `gilt verify` in
the project or `gilt prove FILE` for a standalone source.

With the standalone server, place the cursor on `n` in
`program { let n = 1; print(n); }` and run `:lua vim.lsp.buf.rename("count")`.
The edit changes both occurrences in the current revision. In a `gilt.json`
project, the server refuses edits to contracts and trusted examples listed
in the saved manifest or an unsaved revision. Review those files separately.

With Neovim 0.11, put `gilt` and `z3` on your `PATH`. Save this as
`repair.lua` beside the directory you will create. It adds `:GiltVerify`
to the current buffer and shows the first diagnostic for that revision.

```lua
local buf = vim.api.nvim_get_current_buf()
local id = vim.lsp.start({
  name = "gilt",
  cmd = { "gilt", "lsp" },
  root_dir = vim.fs.root(buf, "gilt.json"),
  handlers = {
    ["gilt/verificationInvalidated"] = function()
      print("Verification expired. Run :GiltVerify again.")
    end,
  },
})

vim.api.nvim_buf_create_user_command(buf, "GiltVerify", function()
  local client = vim.lsp.get_client_by_id(id)
  local doc = vim.lsp.util.make_text_document_params(buf)
  doc.version = vim.lsp.util.buf_versions[buf]
  client:request("gilt/verify", { textDocument = doc }, function(err, result)
    if vim.api.nvim_get_current_buf() ~= buf or
        vim.lsp.util.buf_versions[buf] ~= doc.version then return end
    if err then print(err.message); return end
    local status = result.status
    local d = result.diagnostics[1]
    if d and d.code == "solver" then status = "verification unavailable" end
    local msg = ("%s: %s (%s, %s, v%d)"):format(
      result.scope, status, result.proofMode, result.protection, doc.version)
    if d then msg = msg .. "\n" .. d.message end
    if d and d.counterexample then
      msg = msg .. "\n" .. vim.json.encode(d.counterexample)
    end
    print(msg)
  end, buf)
end, {})
```

```sh
gilt init repair
nvim --clean repair/src/main.gilt -c 'luafile repair.lua'
```

1. Put the cursor on `x` in the body of `matches_byte`. Press `CTRL-]`
   to jump to the parameter and `K` to see its type, `u8`.
2. Change only the body to `(x == 8)`. Run `:GiltVerify` without saving.
   The postcondition fails for `x` equal to `7` or `8`.
3. Restore `(x == 7)` and run `:GiltVerify` again. `proved` with `inline`
   and `project` means the document's functions meet the saved project
   contract. Save and run `gilt verify repair/src/main.gilt` to check
   formatting, lint and examples too.

Without Z3, the same jump still works. `:GiltVerify` reports verification
unavailable. Install Z3 and restart the client if its `PATH` changed.
`checked` means there were no functions to prove. `incomplete` means the
solver could not decide. Neither result proves the contract.

### Navigation and rename

Use definition, references and hover for functions, parameters and match
bindings. In `fn size(byte: uint8) -> u8 { byte }`, hover over `uint8` to
see `u8` and its range of 0 through 255. Go to definition on the final
`byte` to find the parameter.

Try `fn echo(float64: float64) -> float64 { float64 }` in a `.gilt` file.
Hover over the type after the colon to see `float64: f64`
and IEEE 754 binary64. `gilt fmt` shortens both type annotations to `f64`
and keeps the parameter name. Replace all four occurrences with `string`.
Hover now describes immutable Unicode text. Editors with semantic
highlighting mark only the two type annotations. Go to definition on
the last `string` to find the first one.

In a `program`, you can inspect locals, arrays and byte slices.
Hover distinguishes a buffer owner from a borrow. The editor proof request
does not support runtime programs or views.

Definition and references follow direct imports in `modules.json`, including
unsaved provider edits. Edition 1 sources remain independent. For a workspace
rename, open every file that needs an edit and use a client that can apply
versioned edits in one transaction. Preview the changes before applying
them. If rename is unavailable, inspect references manually. The server
leaves trusted contracts and examples unchanged. Review those separately.

## Prove a search invariant

Run the production compiler with Z3 in the checkout:

```sh
gilt induction examples/search-induction.gilt
gilt induction examples/search-induction.gilt --jsonl
```

In this example, state `0` is idle, `1` is pending and `2` is terminal.
Event `0` starts a request, `1` cancels it and larger values deliver a
response. The proof covers all `u64` events. It checks that the state
stays within these three values. It cannot tell which request a response
belongs to.

Define `initial(state)`, `invariant(state)` and `admitted(state, event)`
as Boolean functions. `step(state, event)` returns the next state.
Use `u8`, `u16`, `u32`, `u64` or `bool` for each input and omit recursion. The command
checks that at least one initial state exists and every initial state
satisfies the invariant. At least one invariant state must admit an event.
For each admitted pair, `step` must meet its preconditions, execute safely
and return an invariant state.

With `--json`, read `initial` and `step` in the `symbolic-induction` result.
With `--jsonl`, require a final summary with exit `0`. A failed check exits
`1`. A solver timeout, unknown answer or tool failure leaves the proof
incomplete and exits `3`.

## Protect a shared eligibility rule

With the Rust compiler and Z3, take a snapshot from the reviewed revision:

```sh
gilt baseline examples/eligibility.gilt --pin-dependencies --out reviewed.json
```

Keep that file in trusted storage. After editing the source, run:

```sh
gilt prove examples/eligibility.gilt --baseline reviewed.json
```

Both `debit` and `credit` use `eligible` in their contracts. The snapshot
protects `eligible`, `funded` and `positive`. Changing `amount > 0` to
`amount >= 0` in `positive` fails at its call in `funded`. You can still
rewrite the debit and credit bodies if they satisfy the reviewed contracts.
Each contract separately requires an unauthorized transfer to leave the
balance unchanged.

An older snapshot can label both an integer and a record or enum `u16` or
`u32`. If gilt reports `review-required` because the type is ambiguous,
check each use in the original reviewed revision. Approve a new snapshot
from that revision before checking the edit.

## Try faulty withdrawals

Use the Rust compiler and Z3 to check which mistakes a withdrawal contract
and independent examples catch. Save this as `review.gilt`:

```gilt
fn debit(balance: u64, amount: u64) -> u64
    ensures result <= balance;
{
    if amount <= balance { balance - amount } else { balance }
}
```

Save these tests as `cases.gilt`:

```gilt
test partial { debit(100, 30) == 70 }
test full { debit(100, 100) == 0 }
test insufficient { debit(100, 101) == 100 }
```

```sh
gilt contract-alternatives review.gilt --examples cases.gilt
```

The command tries three bodies in memory. All three satisfy the contract.
The tests reject returning zero and returning the original balance. They
miss a withdrawal that skips amount 7. Replace the `ensures` clause in a
copy with `ensures result == (if amount <= balance { balance - amount } else { balance });`
and run the command on that copy. The contract now rejects all three.
Other faulty implementations could still pass.

Supply one function with the signature above and no `decreases` clause.
Only tests in `--examples` count. They run with preconditions enforced and
postconditions checked separately. Add `--json` for individual results.
Survivors are advisory. Incomplete checks exit nonzero.

## Replay a stale search response

Run `gilt history examples/search-history.gilt` in the gilt checkout with
the production compiler. Use `--json` or `--jsonl` for a single summary.
The interpreter starts idle at epoch zero. A start while idle assigns
the next ticket. Cancellation leaves its response pending. Each pending
ticket can respond once, in any order.

The file supplies two functions with parameters `(epoch: u64, active: bool,
ticket: u64)` and a `bool` result. Only the active request's own response
should publish results and end that request. Try changing `publish` to
return `active`, or `keep_active` to return `false`. Each change fails on
`start 1, cancel 1, start 2, respond 1`. The old response must leave request
2 active without publishing anything. Restore the original body and rerun
the command to replay the same events.

A pass covers six histories through four events. Each depth cutoff leaves
longer histories unchecked. This cannot prove induction over arbitrary
states. The model has no scheduler or delivery deadline, so it cannot
establish fairness or eventual completion.

## Replay a Boolean contract offline

The Rust compiler can check a single call-free Boolean function without
Z3. Save this example as `flag.gilt`:

```text
fn flag(x: bool) -> bool requires x; ensures result; { x }
```

Save the reviewed contract as `review.json`:

```json
{
  "schema_version": 1,
  "semantics": "proof-pure-unsigned-v2",
  "functions": {
    "flag": {
      "parameters": [["x", "bool"]], "returns": "bool",
      "requires": ["x"], "ensures": ["result"]
    }
  }
}
```

```sh
gilt obligation flag.gilt --function flag --baseline review.json --generate flag.cert
gilt obligation flag.gilt --function flag --baseline review.json --replay flag.cert --json
```

Use the same compiler binary and unchanged inputs. A successful replay
checks that `true` satisfies the precondition and that neither Boolean
input satisfies the translated violation query. It trusts the compiler's
source translation. Look for `certificate_replay: "passed"`. The command
accepts up to 12 Boolean parameters and reports its size limits in JSON.

The standalone compiler can replay the original `boolean-split-v1`
certificate offline. Record the SHA-256 digest of the reviewed production
compiler when you generate the certificate. Obtain this digest independently
of the certificate. For example, with the reviewed binary at `./gilt`:

```sh
sha256sum ./gilt > producer.sha256
```

On the review machine, put `sha256sum` and the standalone compiler on
`PATH`. Use the trusted digest file and the original source and baseline:

```sh
read -r GILT_REPLAY_PRODUCER_SHA256 file < producer.sha256
export GILT_REPLAY_PRODUCER_SHA256
gilt obligation flag.gilt --function flag --baseline review.json --replay flag.cert --json
```

Standalone replay checks that both recorded queries match the source translation.
The witness must satisfy the source preconditions and the admission query.
The checker verifies every split and evaluates the violation query at each
leaf. JSON field order does not matter.
`certificate_replay: "passed"` covers the named function. Solver proof,
executable execution and translation validation remain `not_run`.

To require the same check before publishing a web module, run:

```sh
gilt build flag.gilt --baseline review.json --target web --out app --require-replay flag.cert
```

Use a new directory and a single call-free Boolean function. The build
still requires Z3. It replays the certificate even on a proof cache hit.
`--replay-timeout-ms` defaults to 10000 and accepts 0 through 60000.
Zero expires immediately. A missing solver or invalid replay budget
exits with status 2. The JSON on stdout includes `error` and marks
the proof, replay, execution and translation checks `not-run`.
Check `source_proof.status` and
`certificate_replay` in `app/build.json`. A pass covers the source
obligation. Read each artifact's `execution` and `translation_validation`
separately. A failed check leaves the output unpublished.

Without `--require-replay`, the build and each artifact report
`certificate_replay: "not-run"`. A transfer policy with `u64` balances
falls outside the Boolean fragment. Requiring replay blocks publication
even when Z3 proves the transfer contract.

## Build a standalone compiler

In the gilt repository on GNU/Linux, install GCC and Z3. Choose two new
directories for the compiler stages:

```sh
bootstrap/gilt bootstrap first
first/gilt-driver rebuild second
second/gilt-driver --version
second/gilt-driver --help
second/gilt-driver skills
second/gilt-driver prove examples/unions.gilt
```

The checkout and Linux archive include `bootstrap/gilt` only to build
the first stage. Every stage uses `gilt-driver` and omits the shell script.
The archive's top-level `gilt` remains the production compiler.

On GNU/Linux x86-64, you can also
[install a signed archive with `--trial`](https://github.com/razzeee/gilt/blob/main/docs/development.md#try-the-standalone-linux-compiler).
Use the printed `stage/gilt-driver` path in place of `second/gilt-driver`.
The stage prints its version, help and skill offline. Save the skill's
example as `keep.gilt` and run `second/gilt-driver check keep.gilt --json`.
Expect 256 verified inputs without Z3. See the [trial commands and limits](https://github.com/razzeee/gilt/blob/main/docs/trial-capabilities.md)
for tool requirements. Return to
the previous compiler by calling its original path. The trial leaves the
default launcher and projects unchanged.

The second compiler checks the union example with Z3. It can build
single-file programs without Cargo. See the [standalone guide](https://github.com/razzeee/gilt/blob/main/docs/profiling.md#standalone-compiler)
for supported targets and limits.

Run `second/gilt-driver --cli-version 2 prove examples/broken.gilt`
to see a failing proof. The type check passes, but `x + 1` overflows at
255. The command exits 1 and reports that input. It skips examples and
baseline checks. Omit the path inside a project to prove all selected
sources. In a reviewed project, run
`second/gilt-driver --cli-version 2 verify --trusted-ref HEAD` to check
exact contracts and their helpers. If the project uses schema 2 snapshots
from `baseline --pin-dependencies`, the driver first checks the Git source
against the reviewed definitions, call targets and type layouts. A mismatch
blocks proof even if the candidate matches the snapshot.
Add `--allow-compatible` to compare
integer and Boolean contracts. A passing comparison preserves every reviewed
input and excludes new results on those inputs. The driver then proves the
candidate bodies. If the file defines `invariant`, read `initial` and `step`
in the `symbolic-induction` result. Protected builds require exact contracts.

Set your editor's language server command to `second/gilt-driver lsp` with
an absolute path to the executable. Open a buffer with
`fn answer() -> u8 {` and finish it with ` 42 }`. The standalone server
reports the missing expression and clears the diagnostic on the next
full-document update. If a complete frame contains malformed JSON, the
server returns error `-32700` and keeps the previous document version.
Send the corrected update on the same connection.

Add `fn read()->u8{answer()}` on the next line.
Move `answer` below `read` without saving. Go to definition on `answer()`
to check that the editor jumps to the new line. Format the document to
apply the same changes as `second/gilt-driver fmt`. The standalone server
shows document symbols and hover for pure functions and their parameters.
Use the Cargo compiler for `gilt/verify`.

To try navigation across files, create a directory outside any `gilt.json`
project and run these commands inside it:

```sh
echo 'fn size()->u8{1}' > lib.gilt
echo 'fn read(size:u8)->u8{size()+size}' > use.gilt
echo '[{"file":"lib.gilt"},{"file":"use.gilt","imports":[0]}]' > modules.json
```

Open both files. Insert a blank line above `size` without saving. Go to
definition on `size()` in `use.gilt`. The editor should jump to the second
line in `lib.gilt`. Rename the function to `width`. The preview should
change the declaration and the call, leaving the parameter `size` and
its use after `+` alone.

The server follows direct imports for navigation. Diagnostics still check
one file at a time. Workspace function rename requires transactional
text edits and an open buffer for every file that needs an edit. The
server checks the current and proposed modules before returning edits.
Finish incomplete declarations before renaming. The standalone server
declines renames in `gilt.json` projects to protect trusted inputs.

On GNU/Linux x86-64, rebuild without a C compiler:

```sh
first/gilt-driver rebuild next --backend direct
next/gilt-driver samples examples/transfer.gilt
```

The direct route needs Z3. Omit `--backend direct` to use GCC and GNU sed
with Z3. Both routes compare the generated compiler and scanner tables
with the installed copies before publishing `next`. Expect
`examples passed: 7` from `next/gilt-driver`.

On Linux x86-64, save this policy as `reviewed.gilt`. It returns zero for
lengths above 255. The guard keeps the conversion within the byte range.

```gilt
fn packet(length: u16) -> u8
    ensures result == if length > 255 { 0 } else { length };
{
    if length <= 255 { convert<u8>(length) } else { 0 }
}
```

```sh
cp reviewed.gilt packet.gilt
second/gilt-driver check packet.gilt
second/gilt-driver prove packet.gilt --baseline reviewed.gilt
second/gilt-driver build packet.gilt --baseline reviewed.gilt --backend direct --out packet-app
printf '0 255\n0 256\n0 65535\n' | packet-app/program
```

`check` tries all 65,536 lengths. Each input line starts with the function
index `0`. The program prints `255`, `0` and `0` on separate lines.
Replace the body in `packet.gilt` with `{ convert<u8>(length) }` and rerun
`check`. The first failing length is 256.

For signed adjustments, build the [temperature example](https://github.com/razzeee/gilt/blob/main/tests/fixtures/adjust.gilt)
with the installed C backend:

```sh
cp tests/fixtures/adjust.gilt adjust.gilt
second/gilt-driver check adjust.gilt
second/gilt-driver build adjust.gilt --baseline tests/fixtures/adjust.gilt --target native --backend c --out adjust-app
printf '0 -120 -8\n0 -120 -9\n0 127 1\n' | adjust-app/program
```

`check` tries all 65,536 pairs. The program prints `-128`, `-120` and `127`.
It keeps the original reading when the sum falls outside the signed byte
range. Replace the first guard with `false` in `adjust.gilt` and run
`second/gilt-driver prove adjust.gilt --baseline tests/fixtures/adjust.gilt --json`.
The report points to `reading + delta` and gives a pair whose sum is below
`-128`.

To check a Unicode label policy, keep the reviewed file separate from the
copy you edit:

```sh
cp tests/fixtures/label-slice.gilt candidate.gilt
second/gilt-driver prove candidate.gilt --baseline tests/fixtures/label-slice.gilt --json
second/gilt-driver samples candidate.gilt
second/gilt-driver build candidate.gilt --baseline tests/fixtures/label-slice.gilt --target native --out labels
```

The proof checks that every admitted slice has the requested scalar count
and fits in 32 UTF-8 bytes. It assumes enough memory for the result.
The examples check concrete values, including an empty label and a slice
containing an emoji. The installed C backend runs the examples when it
starts `labels/program`. To call the policy from C, compile the published
source with `GILT_LIBRARY` to omit the example runner:

```sh
cat > caller.c <<'EOF'
#include <stdint.h>
#include <stdio.h>
typedef struct { const uint8_t *data; uint64_t len; } gilt_utf8;
int32_t gilt_c_v1_label(gilt_utf8, uint64_t, uint64_t, gilt_utf8 *);
void gilt_utf8_release(gilt_utf8 *);

int main(void) {
    const uint8_t bytes[] = "a😀é";
    gilt_utf8 input = {bytes, sizeof bytes - 1}, out = {0};
    int status = gilt_c_v1_label(input, 1, 2, &out);
    if (status) return status;
    fwrite(out.data, 1, out.len, stdout);
    gilt_utf8_release(&out);
}
EOF
cc -std=c11 -DGILT_LIBRARY labels/program.c caller.c -o caller
./caller
```

The caller prints `😀é`. Keep the input bytes readable until the call
returns. Start and count use Unicode scalars. The returned bytes remain
valid after you free the input. Release each successful result once.
The output stays unchanged on failure. Status 1 means invalid arguments
or malformed UTF-8, 2 means allocation failed or exceeded the 1 MiB call
budget, and 3 means a precondition or slice bounds check failed.
The installed stage exports string results with `string` and `u64`
parameters. Use addition for arithmetic in label preconditions.

To try an edition 1 project, use a new directory:

```sh
mkdir -p demo/src
cp examples/transfer.gilt demo/src/
printf '%s\n' '{"edition":1,"sources":["src"],"verify":{"contracts":"contracts.json","proof":"required"}}' > demo/gilt.json
(cd demo/src && ../../second/gilt-driver check --jsonl)
second/gilt-driver check demo/src/transfer.gilt --edition 1
```

`check` searches for the nearest `gilt.json` up to and including the
directory containing `.git`. A directory argument selects listed sources
under that directory. Each `.gilt` file gets its own `types`
result. Files cannot call functions in other files. Check the final JSONL
summary for exit 0. Exit 1 means a check failed, 2 means an invalid command
or project, and 3 means the run was incomplete.

The standalone check uses `realpath` and `sort`. It checks types
without running examples or reading contracts. Use `--edition 1` with an
explicit file. A file with `--json` alone requests the legacy exhaustive
check.

### Inspect a package API

With the installed self-hosted compiler and Node.js, try this in a fresh directory:

```sh
mkdir src
cat > src/prices.gilt <<'EOF'
//! Prices and discounts.

fn valid(x: u8) -> bool
{
    (x <= 50)
}

/// Return the discount percentage unchanged.
fn discount(x: u8) -> u8
    requires valid(x);
    ensures (result == x);
{
    x
}
EOF
cat > gilt.json <<'EOF'
{
  "edition": 1,
  "sources": ["src"],
  "verify": {"contracts": "contracts.json", "proof": "required"},
  "package": {
    "name": "shop",
    "version": "1.0.0",
    "exports": [{"module": "prices", "symbols": ["discount"]}]
  }
}
EOF
gilt package api
gilt package api . --json
```

Use a lowercase package name starting with a letter. Separate words with
hyphens. Use three decimal version components without leading zeroes.
Each module names a file relative to one source root. For example,
`sales/prices` selects `src/sales/prices.gilt`. If `sources` lists the file
itself, use its stem `prices`. List each module once and
give it a nonempty list of function names. A module must match exactly one
file across all source roots.

The only export here is `prices.discount`. The JSON `types` map describes
integer ranges and the ordered variants of `Option` and `Result`. The
`definitions` map includes `prices.valid` because the precondition calls it.
Inspection checks project types. Run `gilt verify` with reviewed contracts
to check the promises.

### Use a local package in a runtime program

On Linux, use the Cargo compiler with the native C backend. This example
creates two sibling projects. Run it in an empty directory.

```sh
mkdir -p app/src colors/src
cat > colors/gilt.json <<'EOF'
{
  "edition": 1,
  "sources": ["src"],
  "verify": {"contracts": "contracts.json", "proof": "required"},
  "package": {
    "name": "colors",
    "version": "1.0.0",
    "exports": [{"module": "channel", "symbols": ["invert"]}]
  }
}
EOF
echo 'fn invert(x:u8)->u8 { 255-x }' > colors/src/channel.gilt
cat > app/gilt.json <<'EOF'
{
  "edition": 1,
  "sources": ["src"],
  "verify": {"contracts": "contracts.json", "proof": "required"},
  "dependencies": [{"name": "colors", "path": "../colors"}]
}
EOF
cat > app/src/main.gilt <<'EOF'
program {
    import colors.channel.invert;
    print(invert(213));
}
EOF
gilt runtime app/src/main.gilt --check
gilt runtime app/src/main.gilt --out first
first/program
gilt runtime app/src/main.gilt --review first/build.json --out second
```

The program prints `42`. `--check` resolves imports and checks the program
without running a C compiler. Each manifest names its direct dependencies
and their paths relative to that manifest. The name must match `package.name`.
A module can import a public function from its own dependencies before its
first declaration. Resolution runs offline and executes no package scripts.

Inspect `dependency_graph` in `build.json` for the imports, public signatures,
manifest hashes and module source hashes. Move the tree together to keep the
same graph identity. Editing a transitive module changes the identity. A build
against the old review then fails without publishing the new directory.

Use unsigned scalar functions without contracts or recursion. The runtime
checks argument ranges and arithmetic. For a procedure that updates caller
variables, export a runtime block in its own module. For example, export
`copy` in `channel` and replace the contents of `channel.gilt` with:

```gilt
runtime copy(input, dest, written) {
    let value = input[0];
    dest[0] = value;
    written = 1;
}
```

The caller supplies distinct variable names for the bindings:

```gilt
program {
    import colors.channel.copy;
    bytes a[1];
    bytes b[1];
    a[0] = 42;
    let n = 0;
    copy(a, b, n);
    assert(n == 1);
    print(b[0]);
}
```

The compiler checks each block at its call sites. Its local variables stay
inside the block. Declare any `std.v1` services at the top of the module
that calls them. These builds provide runtime checks only. The installed
compiler, verified execution, task tracing and other backends do not support
local imports.

### Wrap a trusted native library

The Cargo compiler supports one `bytes-v1` binding per Linux C program.
Review the adapter and the shared library before approving the package.
Both run with the privileges of the program. The runtime cannot prove that
C respects its memory bounds, borrowed lifetimes or declared effects.

Try this example in an empty directory with GCC and `readelf` installed:

```sh
mkdir shift
echo 'unsigned char shift(unsigned char x) { return x+1; }' > shift/shift.c
gcc -shared -fPIC shift/shift.c -o shift/libshift.so
cat > shift/adapter.c <<'EOF'
extern uint8_t shift(uint8_t);
GiltStatus gilt_open(void *arena, uint64_t size) { return GILT_OK; }
GiltResult gilt_step(void *arena, uint32_t op, const uint8_t *input,
                     uint64_t n, uint8_t *output, uint64_t cap) {
    if (n > cap) return (GiltResult){GILT_SHORT};
    for (uint64_t i=0; i<n; i++) output[i]=shift(input[i]);
    return (GiltResult){GILT_OK,n,0};
}
void gilt_close(void *arena) {}
EOF
cat > shift/bytes.gilt <<'EOF'
runtime transform(src,dst) {
    let h = native.open(64);
    assert(h.ok);
    let r = native.step(h,0,src,0,1,dst,0,1);
    assert(r.ok && r.count==1);
    let done = native.close(h);
    assert(done.ok);
}
EOF
digest() { sha256sum "$1" | cut -d' ' -f1; }
cat > shift/gilt.json <<EOF
{
  "edition":1, "sources":["."],
  "package":{"name":"shift","version":"1.0.0",
    "exports":[{"module":"bytes","symbols":["transform"]}]},
  "native":{"target":"linux-c","services":["native"],"abi":"bytes-v1",
    "max_bytes":64,
    "adapter":"adapter.c","adapter_sha256":"$(digest shift/adapter.c)",
    "library":"libshift.so","library_sha256":"$(digest shift/libshift.so)"}
}
EOF
cat > gilt.json <<EOF
{
  "edition":1, "sources":["main.gilt"],
  "dependencies":[{"name":"shift","path":"shift"}],
  "trusted_native":{"shift":"$(digest shift/gilt.json)"}
}
EOF
cat > main.gilt <<'EOF'
program {
    import shift.bytes.transform;
    bytes a[1]; bytes b[1]; a[0]=41;
    transform(a,b);
    print(b[0]);
}
EOF
gilt runtime main.gilt --out first
first/program
gilt runtime main.gilt --review first/build.json --out second
```

The program prints `42`. The application pins the package manifest by
SHA-256. The manifest pins both files in the package directory. Use the
library's SONAME as the file name if it has one. The build copies the
library next to `program`. Keep them together and protect that directory
and the dynamic loader environment. System headers and transitive system
libraries remain host dependencies. `--check` checks the declarations and
hashes. Build to check the C signatures and link the library. Inspect
`dependency_graph.packages.shift.native` in `build.json` before using it
for review. Never regenerate pins automatically during a build.

Only package runtime blocks can bind these operations with `let`:

- `native.open(size)` reserves one handle and one zeroed allocation of
  `size` bytes, up to `max_bytes`. Use the arena for all adapter state.
  Only one native owner can be live at once. Programs using both a store
  and a native arena get two allocation slots in `io_limits`, one more
  than the usual limit.
- `native.step(owner,op,input,start,n,output,offset,cap)` checks the `u32`
  operation and both ranges in distinct fixed `bytes` arrays. The adapter
  borrows them for this call only. On success, `.count` is the number of
  bytes written, at most `cap`, and `.value` is an adapter-defined `u64`.
  Ignore the output on failure. A failed step closes the owner.
- `native.close(owner)` releases the arena. Scope exit and runtime errors
  also release it. `gilt_close` must handle partially initialized state if
  `gilt_open` fails.

Each result has `.ok` and `.status`. The compiler supplies the C declarations
and these status codes: `GILT_OK` 0, `GILT_INVALID` 1, `GILT_UNSUPPORTED` 2,
`GILT_LIMIT` 3, `GILT_SHORT` 4, `GILT_CLOSED` 5 and `GILT_HOST` 6.

### Preview package documentation

Run these commands in the package above:

```sh
gilt docs
gilt docs --open
gilt docs --json
```

The first command writes `.gilt/docs/index.html`. Copy the whole `.gilt/docs`
directory to read and search offline. `--open` also launches `xdg-open`.
`--json` prints schema
version 1 without writing the page. Both formats show `prices.discount`,
its `u8` range of 0 through 255 and its `valid(x)` precondition.
Source offsets count bytes, with the end excluded.

Write the module overview on leading `//!` lines followed by one blank
line. Put `///` lines directly above each public function. These lines
describe the API in the author's words. Only the declared contract
determines the proof obligation.

Check `exports["prices.discount"].proof.status` even when the command
succeeds. `verified` means the inline proof covered the current contract
for every input of the declared types that satisfies the preconditions.
`failed` reports a violation. `incomplete` means the preview could not
establish the claim, for example because Z3 was unavailable. The preview
does not compare the contract with a reviewed baseline.

#### Search guides and public APIs offline

Add a guide to the package above:

```sh
mkdir -p guides
printf '# Redeem a voucher\n\nCheck [discount](#prices.discount).\n' > guides/start.md
gilt docs --open
```

Search for `voucher` and open the guide. Follow `discount` to the public
function. The Guides link returns to the guide. The preview reads UTF-8
files in `guides/*.md`. It supports a leading `#` title, `##` sections,
blank lines between paragraphs, inline code and links to API fragments.
It displays raw HTML as text. `gilt docs --json` includes the original
text in `guides["guides/start.md"]`.

If another package lives in `../market`, run
`gilt docs --include ../market --open`. Repeat `--include` for more
packages. The command writes the preview only in the first project.
Search matches public names, descriptions, module overviews, types and
guide text without regard to case. Results show the package name and
version. Use `--json` on each project separately.

#### Compare a symbol across releases

Point the preview at the primary package's trusted release store. Set the
project version to `1.0.0` for an empty history or a version newer than
the latest release.

```sh
gilt docs --store ../releases --open
gilt docs --store ../releases --json
```

Select a version beside the function name. A version marked "not exported"
has no public entry for that symbol. Share the versioned link, for example
`shop-1.0.0.html#prices.discount`. The source link downloads the complete
module for that version, including private helpers.

Expand a change to compare promises. An allowed result shows what the
contract permits. The function can return a different value. In JSON,
`exports["prices.discount"].introduced` gives the first public version.
`history` lists changes through the selected version with the reasons and
witnesses from `gilt package diff`. `removals` lists exports dropped in
this version and their previous promises. Without `--store`, the preview
omits these history fields.

Guide links such as `[discount](index.html#prices.discount)` point to the
guide's own version. When you refresh a preview, gilt removes obsolete
pages and downloads it generated if their contents are unchanged.

#### Show a test beside a function

Leave one blank line after the last function in `src/prices.gilt` and append:

```gilt
test boundary {
    (discount(50) == 50)
}
```

Add this field inside `package` in `gilt.json`:

```json
"examples": {"prices.discount": ["src/prices.gilt::boundary"]}
```

Run `gilt docs --json`. The first entry in `exports["prices.discount"].examples`
shows input `"50"`, expected result `"50"` and status `passed`. This checks
one call. The proof status still depends on verification.

Use exact IDs from `gilt test --list`. Each test must call the selected
function in its own file and compare the result with `==`. Use numeric or
Boolean literals for the arguments and expected result. Change the expected
result to `49` and run `gilt docs`. The preview shows the failed example
with `49` intact. The command reports the test's byte range and exits with
status 1. A missing test points to its entry in `gilt.json`.

#### Check documentation before release

Run these commands in the package directory:

```sh
gilt docs --check
gilt docs --check --json
```

Both commands leave the project and any existing preview unchanged.
Each exported module needs a leading `//!` overview. Attach a `///`
description to each public function. The check runs the selected examples
and checks internal links against the pages it would generate. Use
`--store DIR` to include earlier releases when checking versioned links.

For example, change `[discount](#prices.discount)` in the guide to
`[discount](#prices.missing)`. The check exits with status 1 and reports
the target's byte range in `guides/start.md`. Read `diagnostics` in the
JSON output for source ranges and manifest fields. A successful check
does not establish that the package satisfies its contracts.

### Check a package release candidate

Use the installed compiler with Node.js and Z3. In a fresh directory, create
a sample package and a separate store for a package with no prior releases:

```sh
gilt init sample
node -e '
const fs = require("node:fs");
const path = "sample/gilt.json";
const project = JSON.parse(fs.readFileSync(path));
project.package = {name: "shop", version: "1.0.0",
  exports: [{module: "main", symbols: ["matches_byte"]}]};
fs.writeFileSync(path, JSON.stringify(project));
fs.mkdirSync("releases/shop", {recursive: true});
fs.writeFileSync("releases/shop/history.json",
  JSON.stringify({schema_version: 1, name: "shop", releases: []}), {flag: "wx"});
'
gilt package baseline sample --store releases --json
```

Only create an empty history when you know the package has never shipped.
Keep the store outside the candidate checkout and restrict writes to the
publisher. The trusted `history.json` lists releases in increasing order.
Each entry pins a `version` and the `sha256` of its `VERSION.json` record.
Restore the entire package directory from a trusted copy, including the
`docs` directory and its hashes in `history.json`. gilt checks every
version's pages, guides, JSON and source downloads. It also resolves the
stored inputs and repeats project verification to check the recorded API
and proof results.

The command returns `baseline: null` for the first release at 1.0.0.
Later candidates must have a higher version than the last `baseline`.
The `candidate` includes the compiler version, public API, contract helpers,
project verification results and exact UTF-8 inputs. These include the
manifest, all project sources with their prose and tests, the contract map,
configured examples and optional `guides/*.md` files.

The compiler runs `gilt verify .` on a private copy. Format the sources
and review the candidate's contract map and expected examples first.
Exit 1 reports a failed check, 2 invalid inputs and 3 incomplete verification.
Success leaves the store unchanged. It does not establish compatibility or
approve a version bump.

### Preview a package version

Use the sample and trusted store above. You can leave the version in
`gilt.json` at the last release while you work.

```sh
gilt package diff sample --store releases
gilt package diff sample --store releases --json
```

An empty history gives `minimum_version: "1.0.0"`. Otherwise, the command
verifies the candidate and compares it with the latest release. It leaves
the project and store untouched.

The schema version 1 report lists each changed export in `changes`, with
its old and new promises, file and byte offsets. A removal, rename or
incompatible layout requires a major bump. Changing an integer parameter
or result type also requires a major bump because typed callers require
an exact match. A new export requires a minor
bump. Public description edits appear as patches on the affected exports.
Private edits and guide changes qualify for a package patch. If only the
version changed, `bump` is `unchanged` and `minimum_version` is null.

For integer and boolean signatures, gilt compares both promises with each
revision's own helper definitions. It includes parameter and result ranges.
For example, raising a percentage limit from 50 to 100 requires a minor
bump if all previous guarantees still hold. Lowering it to 30 requires a
major bump because a caller could previously pass 31.

A weaker guarantee on a previously valid input also requires a major bump.
The `witness` gives the `inputs` and the revision that permits the call or
result in `allowed_by`. An `allowed_result` can show why a guarantee broke
even when the body never returns that value. A stricter guarantee with no
lost calls requires a minor bump. Equivalent rewrites qualify for a patch.
They do not prove that the two bodies behave identically.

Exit 0 means the comparison finished, even for a major change. Exit 3
means evidence is incomplete. For example, a timeout or a changed promise
on a union signature blocks the recommendation. The report keeps known
changes and leaves `minimum_version` null. A candidate that violates its
own contract fails verification before comparison. An `unsafe_contract`
witness identifies the revision, clause and hypothetical input or result
that made a contract expression unsafe to evaluate.

### Apply the minimum package version

```sh
gilt package bump sample --store releases
gilt package bump sample --store releases --json
```

Each run verifies the candidate and compares it with the latest release.
The command replaces only `package.version` in `gilt.json`, even if you
entered a higher version. For example, after `1.2.3`, a minor change sets
`1.3.0` and a major change sets `2.0.0`. The store stays unchanged.

The JSON report includes the resulting `version` and an `updated` flag.
The second run above reports `updated: false` if the inputs stayed the
same. Unchanged content, failed checks and incomplete comparisons leave
the manifest untouched.

### Publish a local package

Start with the fresh `sample` and `releases` directories above. Add the
module overview and function description before you review the candidate:

```sh
node -e '
const fs = require("node:fs");
const file = "sample/src/main.gilt";
const docs = "//! Byte comparisons.\n\n/// Return true for seven.\n";
fs.writeFileSync(file, docs + fs.readFileSync(file, "utf8"));
'
gilt docs sample --store releases --check
gilt package diff sample --store releases
gilt package baseline sample --store releases --json > review.json
```

As the store owner, review `review.json` against the intended source,
contracts and expected examples. Check the baseline and minimum version.
To authorize this exact candidate, save the report's `approval` value in
`releases/shop.publish`. Keep the report and store outside the candidate
checkout. Only the publisher should have write access.

```sh
chmod 700 releases
node -e '
const {approval} = require("./review.json");
require("node:fs").writeFileSync("releases/shop.publish", approval,
  {flag: "wx", mode: 0o600});
'
gilt package publish sample --store releases --json
```

On success, the report says `published`. Open `releases/shop/docs/index.html`
to browse the release. `releases/shop/1.0.0.json` contains the verified
inputs, API and proof results. The history pins the record and documentation
by their SHA-256 digests. Later releases keep earlier versioned pages and
source files intact.

Publication requires `flock`, GNU `mv --exchange --no-copy` and a filesystem
that supports atomic directory exchange. The command locks the store,
rechecks the inputs, approval and history, then swaps the package directory
and its documentation together. A busy store, incomplete proof, invalid
documentation or insufficient version leaves the prior release in place.
After a release or any input change, review a new report and replace the old
approval file before publishing again.

### Check a package upgrade in one workspace

Suppose `releases` contains the published `shop` 1.0.0 sample. Your
workspace has its exact source in `shop.gilt` and this caller in `app.gilt`:

```gilt
fn accepts(x: u8) -> bool
    ensures (result == (x == 7));
{
    matches_byte(x)
}

test accepted { accepts(7) }
```

Keep the reviewed caller source in `trusted.gilt` outside the proposed
package. The workspace file `modules.json` lists the existing dependency
first and its caller second:

```json
[{"file":"shop.gilt"},{"file":"app.gilt","imports":[0]}]
```

With the next version in `sample`, run:

```sh
gilt package consumer sample --store releases --workspace modules.json \
  --locked 1.0.0 --baseline trusted.gilt --json
```

The command checks the locked bytes against the trusted history, then
checks the caller in private copies with each dependency. It holds the
caller contracts and tests fixed. It leaves the workspace and store alone.
`calls` names the caller and export. `existing_failure` means the locked
check failed. `upgrade_failure` means only the proposed check failed.
For example, the upgrade can remove an export or change its parameter
type. The report keeps the locked calls so you can locate the break.
Both exit 1. Exit 2 reports invalid inputs.

Exit 0 covers the listed workspace under inline and modular proof.
Exit 3 means incomplete coverage. Examples include extra modules, calls
inside caller contracts and guarantees too weak for a modular proof.
`package` reports the package diff against the latest release. A passing
caller can still see `package.bump` set to `major`.

### Check imports

To check imports separately from an edition 1 project, list modules in
dependency order. Each import is the zero-based index of an earlier file.
Paths are relative to the manifest.

```sh
printf '%s\n' 'fn id(x:u8)->u8 { x }' > demo/id.gilt
printf '%s\n' 'fn use_id(x:u8)->u8 { id(x) }' > demo/main.gilt
printf '%s\n' '[{"file":"id.gilt"},{"file":"main.gilt","imports":[0]}]' > demo/modules.json
printf '%s\n' '[0]' | second/gilt-driver workspace demo/modules.json
```

The first reply reports `checked: 2`. The second reports `checked: 1`
because `id` kept its signature. Both report `typechecked: true` and
`proved: false`. The command neither links modules nor proves contracts.

For an editing session, read the first reply, then send one JSON array
per line with the indices of all changed files. Read one reply after each
line. A changed or unavailable signature triggers a check of direct
callers. Each reply includes all current errors. Restart the command if
you change the manifest.

To preview a body edit with the installed compiler, keep a reviewed
baseline for the edited file. For the `id` example above, save its original
contract before trying a different body:

```sh
second/gilt-driver baseline demo/id.gilt --out demo/id.json
sha=$(sha256sum demo/id.gilt | cut -d' ' -f1)
second/gilt-driver preview demo/id.gilt --function id --baseline demo/id.json \
  --expect "$sha" --workspace demo/modules.json --body 'x + 1' --json
```

`affected_modules` lists `id.gilt` and its importer `main.gilt`. Each
`--body` replaces the original expression in memory. The `workspace` result
covers all modules, including unrelated ones. `proof-pending` means the
candidate passed static checks. It says nothing about overflow at `x = 255`.
The installed preview does not accept `--prove`.

Run named tests without Node or Z3:

```sh
second/gilt-driver test demo --list
second/gilt-driver test demo --filter transfer --json
second/gilt-driver test demo --exact src/transfer.gilt::permitted_transfer --jsonl
```

`--filter` matches a substring of the project-relative `path::name`.
`--exact` requires the full ID. The selection counts describe candidate
tests and include retried trusted failures with `--failed`.
A filtered pass covers only the selected tests. Add `--show-output`
to see each passing expression. `second/gilt-driver test demo --failed` retries
failures from the last completed run. Listing leaves `.gilt/failed.json`
unchanged. A missing retry ID fails the run. Reserve `.gilt/failed.json`
for retry state. Tests refuse to overwrite a reviewed input or a retry
file that changed during the run.

The installed stage also checks the separate files in `verify.examples`.
Each must contain at least one test and no functions. Candidate filters
do not narrow these checks. Look for `trusted-example` results. A retry
runs only previously failing cases, keeping trusted failures separate
from candidate tests with the same name. The Cargo build runs these
trusted cases during `verify`.

To verify the demo with Z3, put the reviewed transfer snapshot under
its project-relative source name:

```sh
{ printf '{"src/transfer.gilt":'; cat examples/transfer.contracts.json; printf '}\n'; } > demo/contracts.json
second/gilt-driver verify demo --jsonl
```

Require `scope` set to `project` and a final `summary` with exit 0.
The installed stage checks formatting, types, lint, candidate tests,
trusted examples when configured, and the proof of each function against
the contract map. `verify.denyWarnings` makes lint warnings fail the run.
A file or subdirectory selects only listed sources under that path.
`scope` then reads `selection`. Test filters are invalid for `verify`.

If Git tracks the reviewed demo, run `second/gilt-driver verify demo --trusted-ref HEAD`
to detect local edits to `gilt.json`, the contract map and any trusted example
files. For a candidate commit, replace `HEAD` with the reviewed commit ID.
The `trusted-tree` result identifies the tree used for the comparison.
Only `--trusted-ref` requires Git.

On Linux x86-64, build the reviewed demo with the installed stage:

```sh
(cd demo && ../second/gilt-driver build --source src/transfer.gilt --backend direct --out app --json)
printf '0 100 20 30 1\n' | demo/app/program
```

The executable prints `1` for the authorized transfer. `--source`
takes one exact project-relative file ID, even from a
subdirectory. The stage verifies every listed program before it emits
the selected one. It reads the manifest's contract map and trusted examples.
Add `--trusted-ref REF` to pin those inputs. For a single file outside
this workflow, use `build SOURCE --baseline FILE`.

In `app/build.json`, look under `verification.results` for the `source`
and `scope` rows. Their IDs should be `src/transfer.gilt` and `project`.
`baseline_sha256` covers the entire contract map. `project_inputs` lists
the path and SHA-256 digest of every verified source, the manifest, the
contract map and the trusted example files. If verification fails,
`--json` prints the verification report and the stage publishes nothing.

Run `second/gilt-driver build --list-targets` to check the installed tools.
The checkout and archive seed use a POSIX shell, GNU coreutils and `cmp`.
C bootstraps and C rebuilds need GNU sed, `CC` or GCC, an assembler and
a linker. Set `GILT_Z3` if `z3` is outside `PATH`. Trusted Git references
require Git. On Linux x86-64, `--backend direct` needs no C compiler.
Web builds use Node. Wasm builds use Clang, `wasm-ld` and Node.

Standalone `prove` inlines calls by default. To check that callers rely
only on published contracts, run:

```sh
second/gilt-driver prove examples/transfer.gilt --modular \
  --baseline examples/transfer.contracts.json --json
```

The stage proves each callee first. It checks that real inputs satisfy
the preconditions and that the caller is safe for every result the
callee's contract permits. It runs the examples separately. A failed
or incomplete proof stops the command before it checks callers.
If the contracts permit a violation, the stage checks the actual bodies.
Read the diagnostic `code` to decide what to do next:

- `counterexample`: the stage replayed the input and confirmed the failure.
  Values are decimal strings. `Option` and `Result` use the native tag and
  payload separated by a space. For example, `Some(255)` is `"1 255"`.
- `contract-insufficient`: the bodies are safe, but the caller needs a
  stronger guarantee. Review the callee contracts.
- `incomplete`: the stage could not confirm a violation or finish the proof.
  The message distinguishes `unknown`, a timeout, a missing or failed solver,
  an unexpected reply and a failed replay. No input is confirmed.

Add `--recheck edited.gilt` to check a second revision against the same
reviewed baseline. The stage reuses identical solver queries only within
that command. On success, `solver_checks` counts the second revision's
proof obligations and `cache_hits` counts the answers it reused.

To see an inline counterexample, run:

```sh
second/gilt-driver prove examples/broken.gilt --json
```

The command exits with status 1. The diagnostic identifies `increment`
and the expression `(x + 1)`. With `x` equal to `255`, the sum exceeds
the `u8` limit. Standalone `prove` and `build` use decimal strings for
counterexample values so JSON readers can preserve every `u64` digit.
`start` and `end` are zero-based byte offsets into `source`, with `end`
excluded. On success, `prove --json` reports the solver check count and
`build --json` prints the published build report. Check the exit status
even when a missing tool or invalid option leaves stdout empty.

For records and enums, use an inline proof:

```sh
second/gilt-driver prove examples/inventory-adjust.gilt --baseline examples/inventory-adjust.contracts.json --json
```

The six queries check admission and safety for three functions. On a
counterexample, the interpreter runs the input before the driver sets
`counterexample_replayed` to `true`. Read `expression` and `counterexample`
in the diagnostic. Nested inputs include field and case names.

```sh
second/gilt-driver build examples/recovery.gilt --baseline examples/recovery.contracts.json \
  --target all --emit module --out modules
```

This builds the JavaScript and Wasm modules. Omit `--emit module` to
include the native executable. Choose a new directory for each build.
The compiler publishes it only after every selected target succeeds.

On Linux x86-64, an installed stage can rebuild its compiler tools
without GCC, an assembler, a linker, Rust or Python:

```sh
first/gilt-driver rebuild installed --backend direct
mv installed relocated
relocated/gilt-driver rebuild direct-stage --backend direct
direct-stage/gilt-driver rebuild direct-next --backend direct
diff -qr direct-stage direct-next
direct-next/gilt-driver prove examples/unions.gilt
```

Each rebuild runs the new scanner, enumerates the scanner rules and proves
them with Z3. A stale C seed, scanner or table stops publication. If `diff`
exits successfully, the two stages contain identical files. `diff` does
not compare permissions. Both stages could share a compiler bug. Omit
`--backend direct` for the independent GCC rebuild.

## Call a prebuilt C library

On Linux x86-64, unpack the
[wgpu-native release](https://github.com/gfx-rs/wgpu-native/releases/download/v29.0.1.1/wgpu-linux-x86_64-release.zip)
in `wgpu`. Use the standalone compiler built above. The compiler and
probe need neither Cargo nor rustc.

Save this as `probe.gilt`:

```gilt
program {
    extern wgpuGetVersion() u32;
    let version = wgpuGetVersion();
    print(version);
}
```

```sh
second/gilt-driver runtime probe.gilt --backend c \
  --library "$PWD/wgpu/lib/libwgpu_native.so" --out probe
./probe/program
```

Version `v29.0.1.1` prints `486539521`. This checks that the program can
call the library without opening a window or selecting a GPU.

Pass one absolute library path. Keep the shared library available when you
run the program. Declare functions at the start of `program`. For example,
`extern draw(u32, u32) u32;` declares the C signature
`uint32_t draw(uint32_t, uint32_t)`. Assign each call to a scalar variable,
as in `let status = draw(width, 480);`. Pass scalar variables or integer
literals. The program checks that each argument fits in 32 bits.

Check each declaration against the library header yourself. The linker
checks symbol names only. A mismatched signature can crash the program.
Only the standalone C backend supports these calls. The compiler rejects
`--verify` because it cannot prove what an external function returns.

## Create an application with the installed compiler

Use the standalone Linux x86-64 compiler. If you rebuilt it, use the path
to `gilt-driver` wherever these examples say `gilt`. Install Node.js 22 or
later for project creation and replay. Builds also need Z3 and `sha256sum`.
Start in an empty directory. You need neither a checkout nor Rust.

```sh
gilt --help
gilt skills
gilt init counter --app counter
gilt replay counter increment increment
```

Expect three JSON lines with counts of 0, 1 and 2. Replay runs the selected
actions without proving the source. Keep `counter/contracts.json` unchanged
when editing `counter/src/main.gilt`. Choose a new directory for each build.

| Output | Standalone compiler | Rust reference compiler |
| --- | --- | --- |
| Application window or site | `--target native`, `--target web` or both | Rejects the `application` manifest field in CLI version 2 |
| Catalog HTTP server | `--target server` | Unsupported |
| Native executable or library without a UI | Executable or object file | Executable, object file, static or shared library |
| JavaScript or Wasm module | `--target web` or `--target wasm` for a source file | `--target web` or `--target wasm` for a source file |

`--target wasm` and `--target all` do not select application hosts.
`gilt build --list-targets` describes ordinary builds. Check for the
`init DIR --app` line in `gilt --help` to identify application support.

To check the editor, start `gilt lsp` as your language server. In the
body of `text_count`, replace `count` with `missing`. Expect an unknown
variable diagnostic. Undo the edit and check that the diagnostic clears.
With Node.js on the language server's path, replace the whole button
function with `fn button_increment(count: u16) -> bool { true }`.
Expect a diagnostic on `true` that asks for a `u8` message. Undo the
edit to clear it. Use `build` with `--json` for the same check. Each source
diagnostic includes the file and byte offsets `start` and `end`.

## Open an application on Linux

Install GCC, pkg-config and the GTK 4 development files.

```sh
gilt build counter --target native --out desktop
./desktop/program
```

The build verifies the project before compiling the executable. Run it with
the GTK 4 runtime in a Wayland or X11 session. Tab to Increment and press
Space. The count should change to 1. Resize the window and click Increment.
The count should change to 2. These steps check the desktop controls.

## Open an application in a browser

Use Python 3 to serve the generated files over HTTP.

```sh
gilt build counter --target web --out site-out
python3 -m http.server --bind 127.0.0.1 --directory site-out
```

Open `http://127.0.0.1:8000/`. Tab to Increment, press Enter, press Space
and click the button. Count should start at 0 and advance once per action
to 3. This checks those actions in the browser. The build verifies the project
before it writes the site.

## Build both applications together

With the Linux dependencies above, choose a new output directory:

```sh
gilt build counter --target native --target web --out pair --json
./pair/native/program
python3 -m http.server --bind 127.0.0.1 --directory pair/web
```

Close the window before starting the server in the same terminal. The compiler
publishes both outputs together and leaves existing directories untouched.
`pair/build.json` records the source proof, services and limits. Compare
`inputs` for changes to sources, contracts, data and the manifest. Compare
`compiler.components` for changes to the installed tools and generators.
The proof covers the source contracts. Check the controls in each
host separately. `--json` prints the receipt on success or diagnostics on failure.

## Try the release checklist

Run `gilt init checklist --app checklist` and replace `counter` with
`checklist` in either build command above. Choose a fresh
output directory. Tab between switches and press Space to toggle each
one. At 4 of 4, activate Publish. Turn off any switch. Progress should
return to 3 of 4, Publish should become unavailable and the Published
message should disappear.

To check the first switch without opening a window, run:

```sh
gilt replay checklist checks__tests_passed
```

In the second view, the switch has `checked: true` and the progress
value is 1. Replay checks the state and view for the actions you supply.

## Search the local catalog

Run `gilt init catalog --app catalog` and replace `counter` with `catalog`
in either build command above. Choose a
fresh output directory. Enter `東京` and press Enter. The link should read
`東京 <Tokyo> & its gardens`. Search for `missing` to see an empty list.
Clear the field and click Search to see all books. Matching is case-sensitive.

Turn on Compact view. The space between books shrinks. Reopen the window
or reload the page to check that the switch stays on. The catalog saves
only `1` for on or `0` for off. Linux uses `gilt/catalog/compact_view`
under the user configuration directory. The browser uses the key
`gilt:catalog:compact_view` in the site's local storage. Missing or invalid
values leave Compact view off. If a write fails, the catalog shows an error
and keeps the current layout. You can still search.

To check the same submissions without opening a window, run:

```sh
gilt replay catalog query=東京 query=missing query=
```

The four JSON lines show the initial view and each submitted result.
Replay does not exercise the clipboard, keyboard or link navigation.

## Search a live catalog

Run `gilt init live --app catalog` and add this property to the top level
of `live/results.json`:

```json
"service": {"url":"http://127.0.0.1:8080/search","maxBytes":65536,"maxRows":64,"timeoutMs":5000}
```

The app sends `GET /search?query=Tokyo` for `Tokyo`. The service chooses
the matches. Return JSON with the same row format as the local catalog:

```json
{"rows":[{"id":"9007199254740993","title":"Tokyo","href":"https://example.org/books/1"}]}
```

Use unique unsigned 64-bit decimal strings for IDs. Send exactly the
fields shown. Titles must contain a non-whitespace character. NUL
characters and extra fields invalidate the response. Send `{"rows":[]}`
to clear previous matches. When a request fails, the last accepted query
and its rows stay together. Select **Retry** to repeat the failed search.
Any edits in the query field stay there for your next search.
The browser needs permission to read the
response if the service uses a different origin.

To control requests in gilt, define `request_search` alongside
`submit_search`. For example, this rule skips empty searches and permits
retries. Review the new function's contract before adding it to your
project baseline.

```gilt
fn request_search(state: u8, message: u8, retry: bool) -> bool
    ensures (result == (retry || (message == 2)));
{
    (retry || (message == 2))
}
```

The hosts call `request_ID` with the message from `submit_ID`. A false
result leaves the current results and pending work unchanged. Without
this function, every valid submission requests a search.

Use a fixed HTTPS endpoint or `http://127.0.0.1:PORT/path`. Redirects
fail. Set positive limits up to 1048576 bytes, 1024 rows and 60000 ms.
While a search runs, choose Cancel to keep the last results or submit
another query to replace the pending search. Both actions stop the old
request. Closing the window or leaving the page also stops it.

Native builds with a service also need libcurl 7.68 and JSON-GLib 1.10
development files. Build `live` as above. The compiler checks
`search.gilt` against `search.contracts.json` and requires the exact
reviewed baseline shipped with the compiler. Live replay runs this proof
too and needs Z3 and `sha256sum`. The proof covers which ticket may
publish a reply.

Optional repository checks: use the repository root at the revision
that built your compiler. To test delivery and ordering in Chromium,
run `node tests/application-live.cjs /path/to/gilt-driver` with
`playwright-core` available and `CHROMIUM` set to the browser executable.
Run `node tests/application-retry.cjs /path/to/gilt-driver` with the same
settings to check recovery after timeouts and invalid responses. Both
commands exit with status zero on success.

## Serve the catalog without JavaScript in the browser

Use the standalone compiler with Node.js and Z3. In the directory where
you created `catalog`, run:

```sh
gilt build catalog --target server --out catalog-site
node catalog-site/server.mjs 8000
```

Open `http://127.0.0.1:8000/?q=Tokyo` with scripts disabled. The initial
HTML contains the Tokyo link. Enter `Café de Flore` and press Enter. The
browser requests `/?q=Caf%C3%A9+de+Flore` and displays the Paris link.
Visit `/` for the initial form or `/?q=` for all books.

For the [live catalog](#search-a-live-catalog), run:

```sh
gilt build live --target server --out live-site
node live-site/server.mjs 8001
```

Open `http://127.0.0.1:8001/?q=Tokyo`. The server requests matches from
the configured service and includes them in the HTML. If the service is
unavailable or returns invalid data, the page returns HTTP 502. A timeout
returns HTTP 504. In both cases the form keeps your query so you can retry.

The server listens on loopback. Use port `0` to choose a free port and
read the URL on stdout. Keep the output directory together. The server
serves the generated stylesheet and browser modules. The HTML includes
the declared layouts, labels, notices and lists. Put the field and submit
button in the same container. Switches and other buttons stay disabled
until the browser starts the application. With scripts enabled,
the browser keeps your edits and uses the results in the page without
repeating the search. Later live searches use the configured service, which
must allow requests from the page's origin. If the page and scripts come
from different builds, the page warns you and keeps the ordinary GET form.

Optional repository check: from the root of the matching compiler revision,
run `node tests/application-resume.cjs /path/to/gilt-driver` with the same
browser settings as the live catalog check to test delayed startup, history
and the GET fallback. Expect exit status zero.

## Choose a build target

Both compilers default to a native executable for the host. The production
compiler combines `native` and the matching platform into one target.
On Linux x86-64, `--target linux-x86_64` is an alias for `--target native`.
You can use `--target linux-arm64 --target macos-arm64 --backend direct`
to request both executables. On Linux ARM64, `--emit object` and
`--emit sharedlib` select ARM64 without an explicit target. In the gilt
repository, choose a new output directory and run:

```sh
gilt build --list-targets
gilt build examples/transfer.gilt --baseline examples/transfer.contracts.json \
  --emit exe --out transfer-app
printf '1 42 0 7 1\n' | transfer-app/program
```

The runner prints `35` for a debit of 7 from 42. The build proves the
source contracts. Running this input checks one result of the executable.

The listing shows the target, output kind, backend and tool availability.
`missing` names a tool to install. `unsupported` means the compiler cannot
produce that output for the target. Check the separate verification line
for Z3.

Use `--target web` or `--target wasm` for a module. Both default to
`--emit module`. To build a native executable and a JavaScript module,
use `--target native --target web` and omit `--emit`. You can also
select two modules:

```sh
gilt build examples/transfer.gilt --baseline examples/transfer.contracts.json \
  --target web --target wasm --out transfer-modules
```

This publishes `program.mjs` and `program.wasm` together. The compiler
lists the selected targets on standard error and builds each one once.
`--target all --emit module` selects every supported module target.
Omit `--emit` with `--target all` to include executables too. A missing
tool or a failed target leaves the output directory unpublished.

The standalone driver limits `all` to `native`, `web` and `wasm`. With
`--emit exe`, `--emit object`, `--emit staticlib` or `--emit sharedlib`,
it selects only `native`. Select each Linux ARM64, macOS or Windows
target separately. For a project executable, use one target per build.

### Web value ABI

With the installed compiler, export pure functions that both targets accept.
Install Node.js, Clang with Wasm multivalue support and `wasm-ld`, then run:

```sh
echo 'fn narrow(x:u16)->u8 {convert<u8>(x)}' > narrow.gilt
gilt runtime narrow.gilt --emit module --out narrow-modules
node --input-type=module <<'JS'
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
const {instance} = await WebAssembly.instantiate(readFileSync('narrow-modules/program.wasm'));
assert.equal(instance.exports.narrow(255), 255);
assert.throws(() => instance.exports.narrow(256), WebAssembly.RuntimeError);
JS
```

The host checks one successful conversion and one trap. For a source proof,
use `gilt build` with a reviewed baseline and guard the conversion so it
succeeds on every input.

Use the production compiler to export pure functions with named values:

```sh
gilt runtime examples/transfer_result.gilt --emit module --out modules
cd modules
```

This command publishes both modules and `build.json` together. It checks
arguments and arithmetic at runtime. It rejects contracts, generic functions and recursion
and provides no source proof or translation validation.

Check `build.json` for `gilt-js-v2` and `gilt-wasm-v1`. When migrating
from `gilt-js-v1`, change byte arguments and expected results such as `7n`
to `7`, including record fields and case payloads.

JavaScript copies records by their exact own field names.
Use `number` for integers through 32 bits, `bigint` for 64-bit integers
and `boolean` for flags. Pass a case as `[tag, payload]`. Tags are zero-based numbers in
declaration order. Use `0n` for an empty case. The module checks nested
fields, integer ranges, tags and pair lengths before running the function.
Returned records are frozen copies. The caller retains its inputs.

Wasm passes records by value in declaration order. Each 64-bit integer takes
one `i64` and uses a JavaScript `BigInt`. Flags and integers through 32 bits
take one `i32` each and use `Number`. Read signed results directly, `u32`
with `value >>> 0` and `u64` with `BigInt.asUintN(64, value)`.
A named enum or nested `Option` or `Result` starts
with an `i32` tag followed by each case's payload in declaration order.
Empty cases take no payload slots. Set every inactive slot to zero.
Scalar `Option` and `Result` keep one shared payload slot, widened to
`i64` if either case holds a 64-bit integer. Sign-extend signed payloads
and zero-extend unsigned payloads. Invalid tags, narrow values and
inactive slots trap. Check arity and integer ranges in the host before
Wasm argument coercion. No pointers or cleanup are required.
Wasm rejects empty records, values or parameter lists over 1000 slots,
and functions with preconditions.

Run this in Node from the output directory:

```sh
node --input-type=module <<'JS'
import { transfer } from './program.mjs';
import { readFileSync } from 'node:fs';
import assert from 'node:assert/strict';
const { instance } = await WebAssembly.instantiate(readFileSync('program.wasm'));
const max = 18446744073709551615n;
assert.deepEqual(transfer(max, 0n, max, true),
  { sender: 0n, recipient: max, accepted: true });
function amount(x) {
  if (typeof x !== 'bigint' || x < 0n || x > max) throw new RangeError('u64');
  return x;
}
assert.throws(() => amount(-1n), RangeError);
const [sender, recipient, accepted] = instance.exports.transfer(
  amount(max), amount(0n), amount(max), 1);
assert.deepEqual([sender, BigInt.asUintN(64, recipient), accepted], [0n, max, 1]);
JS
```

The recipient receives the full `u64` amount. The host rejects `-1n`
before Wasm can interpret its bits as the maximum `u64`.

## Run a Linux ARM64 executable

The standalone compiler can cross-build a single Linux ARM64 target.
With Z3 and `sha256sum` on the build host, run:

```sh
echo 'fn invert(x:u8)->u8 ensures result+x==255; {255-x}' > invert.gilt
gilt-driver build invert.gilt --baseline tests/invert-reviewed.gilt \
  --target linux-arm64 --out arm-cross
```

The compiler skips startup on the build host. On Linux ARM64,
`printf '0 42\n' | arm-cross/program` should print `213`.

The production compiler can write an ARM64 ELF executable without a cross
toolchain. It needs Z3 to prove the source. Use one function that takes and
returns a `u8`. Its body can use the argument, byte literals and arithmetic
operators. Preconditions are unsupported. When you select several targets,
the ARM64 executable goes in `linux-arm64/program` under the output directory.

```sh
echo 'fn invert(x: u8) -> u8 ensures result == 255 - x; { 255 - x }' > invert.gilt
gilt baseline invert.gilt --out invert.json
gilt build invert.gilt --baseline invert.json --target linux-arm64 --out arm-app
printf '0 42\n' | qemu-aarch64-static arm-app/program
```

The first number selects the function. The second supplies its argument.
QEMU emulates ARM64 and should print `213`. On Linux ARM64 hardware, omit
`qemu-aarch64-static` to run the executable natively. The build records
`execution: not-run` in `build.json`. Keep the execution mode and result
with the artifact digest when reporting the run.

## Run a macOS executable

The standalone driver cross-compiles one macOS target at a time with
Clang and `ld64.lld`. Use a separate reviewed source for the baseline:

```sh
echo 'fn invert(x:u8)->u8 ensures result+x==255; {255-x}' > mac-invert.gilt
gilt-driver build mac-invert.gilt --baseline tests/invert-reviewed.gilt \
  --target macos-arm64 --backend direct --out mac-cross
llvm-objdump --macho --private-headers mac-cross/program
```

Use `macos-x86_64` for Intel. Check the CPU, `EXECUTE` file type and
`LC_CODE_SIGNATURE`. On the matching Mac, run
`codesign --verify --strict mac-cross/program` to verify the ad hoc signature.
The driver records startup and execution as `not-run`. Run the program
on the matching Mac to check its output.

Use `invert.gilt` and `invert.json` from the Linux example. The production compiler
writes an ad hoc signed Mach-O executable without an Apple SDK or linker.
With several targets, look for `macos-arm64/program` in the output directory.

```sh
gilt build invert.gilt --baseline invert.json --target macos-arm64 --out mac-app
codesign --verify --strict mac-app/program
printf '0 42\n' | mac-app/program
```

Run the last two commands on macOS 11 or later on Apple silicon. Restore
the executable bit with `chmod +x mac-app/program` if the transfer lost it.
The signature check verifies file integrity. The last command should print
`213`. A cross-build alone records `execution: not-run`.

For Intel Macs, build the x86-64 version with the same inputs:

```sh
gilt build invert.gilt --baseline invert.json --target macos-x86_64 --out intel-app
lipo -archs intel-app/program
codesign --verify --strict intel-app/program
printf '0 42\n' | intel-app/program
```

On macOS 11 or later, expect `x86_64` and `213`. Record the run as `native`
on Intel or `translated` on Apple silicon with Rosetta. With several targets,
the Intel executable goes in `macos-x86_64/program`.

## Build a Windows console program

Both compilers use Z3 to verify the source and write a PE executable
without a Windows SDK or linker. Use one `u64 -> u64` or
`u8 -> u8` function without `requires` that returns its argument or a
literal.

```sh
echo 'fn echo(x: u64) -> u64 ensures result == x; { x }' > echo.gilt
gilt baseline echo.gilt --out echo.json
gilt build echo.gilt --baseline echo.json --target windows-x86_64 --out win
gilt build echo.gilt --baseline echo.json --target windows-arm64 --out win-arm
```

Copy `win` to an x86-64 Windows host or `win-arm` to an ARM64 Windows
host. In PowerShell, change to the copied directory and run:

```powershell
"0 18446744073709551615" | .\program.exe
"0 18446744073709551616" | .\program.exe
$LASTEXITCODE
```

The first call prints `18446744073709551615`. The second exceeds the
`u64` range and exits with status 4. The build report records the source
proof and marks execution as `not-run`. With `gilt-driver`, build one
Windows target per command. For multiple targets with `gilt`, find the
executable under `windows-x86_64/program.exe` or `windows-arm64/program.exe`.
On Windows ARM64, check for machine type `AA64` with `dumpbin /headers
program.exe` before reporting a native run. Windows can also run x64
images under emulation.

## Link a Windows x86-64 DLL

Both compilers use LLVM for Windows DLLs. Install Clang 15 or
newer and `lld-link` on the build host. You can export one `bool -> bool`
or `u8 -> u8` function that returns its argument or a literal. The DLL
checks `requires` on each call. With `gilt-driver`, omit `requires` or use
`requires x;` for a Boolean input or `requires x > N;` for a byte input
and a literal `N` below 255.

```sh
echo 'fn flag(x: bool) -> bool requires x; ensures result; { x }' > flag.gilt
gilt baseline flag.gilt --out flag.json
gilt build flag.gilt --baseline flag.json --target windows-x86_64 \
  --emit sharedlib --backend llvm --out win
```

Copy `win` to Windows. Save this client as `win/client.c`:

```c
#include "program.h"

int main(void) {
    uint8_t out = 17;
    if (gilt_abi_version() != 1) return 1;
    if (gilt_v1_flag(2, &out) != GILT_V1_INVALID_ARGUMENT || out != 17) return 2;
    if (gilt_v1_flag(0, &out) != GILT_V1_PRECONDITION_FAILED || out != 17) return 3;
    return gilt_v1_flag(1, &out) != GILT_V1_OK || out != 1;
}
```

In an x64 Visual Studio developer command prompt, run:

```bat
cd win
cl client.c program.lib
client.exe
echo %ERRORLEVEL%
```

Exit code 0 means Windows loaded `program.dll`, both errors left the
output unchanged and the next valid call returned 1. The cross-build
report records `execution: not-run`.

## Load an Apple silicon dylib

The standalone driver also supports the command below with a standalone
baseline. Use one Boolean or byte identity or constant. You can require
the Boolean input to be true with `requires x;` or set a byte lower bound
with `requires x > 0;`. The driver publishes the LLVM IR in `program.ll`
alongside the dylib and header. Neither macOS target offers static libraries.

Use the same `flag.gilt`, baseline and C client as above. The production
compiler accepts the same functions as the Windows DLL build. Install
Clang 15 or newer and `ld64.lld` on the build host. The linker adds an
ad hoc signature. Cross-compiling this subset needs no macOS SDK.

```sh
gilt build flag.gilt --baseline flag.json --target macos-arm64 \
  --emit sharedlib --backend llvm --out mac
```

Copy `mac` and `win/client.c` to an Apple silicon Mac with the Command
Line Tools installed. Run these commands with `client.c` beside `mac`:

```sh
codesign --verify --strict mac/libprogram.dylib
nm -gU mac/libprogram.dylib
xcrun clang -arch arm64 -Imac client.c -Lmac -lprogram -Wl,-rpath,@loader_path/mac -o client
./client
```

Only `_gilt_abi_version` and `_gilt_v1_flag` should appear. Exit code 0
confirms ABI version 1 and recovery after both rejected calls.

On Linux x86-64, the production compiler builds four libraries with
`--target all --emit sharedlib`.
The direct backend writes `libprogram.so` and `program.h` at the output
root for x86-64 and under `linux-arm64/` for ARM64. LLVM writes the DLL,
import library and header under `windows-x86_64/` and the dylib and
header under `macos-arm64/`. If any build fails,
the compiler publishes none of the libraries.

## Build scalar functions with LLVM

On Linux x86-64, the standalone driver can build up to 256 functions
that take one `u8` or `bool` and return the input or a literal of the
same type. Install Clang 15 or newer and `ld.bfd`. Omit `requires` and `decreases`.

```sh
echo 'fn echo(x: u8) -> u8 ensures result == x; { x }' > echo.gilt
./stage/gilt-driver baseline echo.gilt --out echo.json
./stage/gilt-driver build echo.gilt --baseline echo.json --backend llvm --out echo-app
printf '0 255\n' | echo-app/program
```

The program prints `255`. This checks one call. The source proof covers
every byte. To call the same function from C, replace `--backend llvm`
with `--backend c --emit sharedlib` and choose a fresh output directory.
Include `program.h` and call `gilt_c_v1_echo` with a `uint64_t` input and
a `uint64_t *` output. A null output or an input above 255 returns 1
without writing the result.

The standalone `--backend llvm --emit sharedlib` route accepts functions
that return their single `Option` or `Result` input unchanged. Use `bool`,
`u8` or `u64` payloads. Check `gilt_abi_version() == 1` before calling
`gilt_v1_*` with the tagged values declared in `program.h`.

The production compiler defaults to C for native builds. With Clang 15
or newer on `PATH`, `--backend llvm` emits `program.ll` and compiles it
at `-O2`. If Clang is missing, the build fails. Use `--backend c` to
select C explicitly.

```sh
echo 'fn invert(x: u8) -> u8 ensures result <= 255; { if x == 0 { 0 } else { 255 / x } }' > invert.gilt
gilt baseline invert.gilt --out invert.json
gilt build invert.gilt --baseline invert.json --backend llvm --out invert-app
printf '0 0\n0 2\n' | invert-app/program
```

The runner prints `0` and `127` on separate lines. Only the selected branch
runs, so the first input skips the division. The source proof covers the
contract for every byte. LLVM executables accept `bool`, `u8`, `u16`,
`u32`, `u64`, `i8`, `i16`, `i32` and `i64` parameters and results
without `requires` or `decreases`. Bodies can use calls, `if`,
comparisons, `!`, short-circuit `&&` and `||`, checked arithmetic,
signed negation and `convert<T>`. For tagged values, build a
[shared library](#pass-tagged-values-from-c).

```sh
echo 'fn adjust(x: i8, delta: i8) -> i16 ensures result == x + delta; { convert<i16>(x) + convert<i16>(delta) }' > adjust.gilt
gilt baseline adjust.gilt --out adjust.json
gilt build adjust.gilt --baseline adjust.json --backend llvm --out adjust-app
printf '0 -128 -1\n0 127 1\n' | adjust-app/program
```

The runner prints `-129` and `128`. Both operands widen before addition.
The public interface uses whitespace-separated decimal tokens. Each call
starts with a zero-based function number. Only signed arguments accept
`-`. The runner checks each argument against its declared range before
passing it to the internal function. Internal arguments and results use
64 bits with sign extension for signed values and zero extension for
unsigned values and Booleans. Each result occupies one decimal line.
End of input between calls succeeds. An incomplete call, malformed
token or out-of-range argument exits with status 4. An evaluated
arithmetic or conversion failure exits with status 3.

To compare both backends from the repository root, use the same reviewed
contracts and select each function by its zero-based position in the file:

```sh
for backend in c llvm; do
  gilt build examples/transfer.gilt --baseline examples/transfer.contracts.json \
    --backend "$backend" --out "transfer-$backend" || exit 1
  printf '1 18446744073709551615 0 1 1\n2 18446744073709551615 0 1 1\n' |
    "transfer-$backend/program"
done
```

Both programs should print `18446744073709551614` for the debit and `1`
for the credit. Each `build.json` identifies the backend. The source proof
and these two calls leave translation validation unchecked.

## Build a scalar function without native build tools

On Linux x86-64, both compilers can write an ELF executable directly.
Both need Z3. The production compiler accepts nonrecursive scalar functions
with `bool` and signed or unsigned 8, 16, 32 and 64-bit integers.
You can combine nested calls with `convert<T>`, checked arithmetic,
comparisons, `if`, `!`, `&&` and `||`. Use simple comparisons in
`requires`. The compiler checks each
caller against the callee's preconditions.

For scalar programs that use only `bool`, `u8` and `u64` without conversions,
mix `u8` and `u64` only in a single function without `requires`. The direct
backend rejects mixed widths in this subset when functions call each other
or the mixed function has a precondition.

```sh
cat > echo.gilt <<'EOF'
fn second(x: u8, y: u8) -> u8 requires y > 0; ensures result == y; { y }
fn echo(x: u8) -> u8 ensures result == x; { x }
fn fixed(x: u8) -> u8 ensures result == 42; { second(x, echo(42)) }
EOF
gilt baseline echo.gilt --out echo.json
gilt build echo.gilt --baseline echo.json --backend direct --out echo-app
printf '0 3 255\n1 17\n2 0\n' | echo-app/program
```

The runner numbers functions in declaration order, starting at zero.
Pass the entry number followed by arguments in parameter order. This
example prints `255`, `17` and `42` on separate lines. `0 3 0` violates
the precondition of `second` and exits with
status 4. The production build report records the source proof and leaves
executable validation marked `not-run`.

```sh
cat > reading.gilt <<'EOF'
fn reading(x: i8, fallback: u32) -> i64
    ensures result == (if x < 0 { x } else { fallback });
{
    if x < 0 { convert<i64>(x) } else { convert<i64>(fallback) }
}
EOF
gilt baseline reading.gilt --out reading.json
gilt build reading.gilt --baseline reading.json --backend direct --out reading-app
printf '0 -128 0\n0 127 4294967295\n' | reading-app/program
```

The runner prints `-128` and `4294967295`. It checks decimal arguments
against the declared range before each call. Only signed inputs accept
`-`. Internal arguments and results occupy 64 bits. Signed integers use
sign extension. Unsigned integers and booleans use zero extension.
End of input between calls succeeds. An incomplete call, malformed token
or out-of-range argument exits with status 4 and preserves earlier replies.
Arithmetic and conversion failures exit with status 3.

The production direct backend also accepts `Option` and `Result` with
`bool` payloads and signed or unsigned integers of 8, 16, 32 or 64 bits.
Pass the tag followed by the decimal payload.
Use `0 0` for `None`, `1 n` for `Some(n)`, `0 n` for `Ok(n)` and `1 n`
for `Err(n)`. The runner prints tagged results in the same format.

```sh
cat > pick.gilt <<'EOF'
fn pick(x: Result<u64, bool>, fallback: Option<u64>) -> Option<u64> {
    match x {
        Ok(n) => Some(n),
        Err(use_fallback) => if use_fallback { fallback } else { None }
    }
}
EOF
gilt baseline pick.gilt --out pick.json
gilt build pick.gilt --baseline pick.json --backend direct --out pick-app
printf '0 0 18446744073709551615 0 0\n0 1 1 1 42\n' | pick-app/program
```

The first call prints `1 18446744073709551615`. The second prints `1 42`.
An invalid tag or a payload outside the selected case's range causes exit
status 4. For example, `0 1 2 0 0` supplies `2` for a boolean.
Programs with tagged parameters or results bypass the native function cache.

```sh
cat > flip.gilt <<'EOF'
fn flip(x: Result<i8, u8>) -> Result<u8, i8> {
    match x { Ok(n) => Err(n), Err(b) => Ok(b) }
}
EOF
gilt baseline flip.gilt --out flip.json
gilt build flip.gilt --baseline flip.json --backend direct --out flip-app
printf '0 0 -128\n0 1 255\n' | flip-app/program
```

The runner prints `1 -128` and `0 255`. It checks the selected case before
calling `flip`, so `0 0 255` and `0 1 -128` each exit with status 4.
Each tagged argument uses two 64-bit words, tag then payload. Signed payloads
are sign-extended and unsigned payloads are zero-extended. The callee
returns the tag in `r8` and the payload in `rax`.

To reuse machine code across production builds of `echo.gilt`, use a
private cache directory. Each build still proves the source against
`echo.json` and resolves calls at their new addresses.

```sh
export GILT_NATIVE_CACHE="$(mktemp -d)"
export GILT_NATIVE_CACHE_BYTES=1048576
export GILT_PROFILE="$(mktemp -d)"
gilt build echo.gilt --baseline echo.json --backend direct --out first-app
sed 's/echo(42)/42/' echo.gilt > edited.gilt
gilt build edited.gilt --baseline echo.json --backend direct --out edited-app
grep -E 'native\.(functions_|cache_retained_bytes)' "$GILT_PROFILE"/*.json
```

The second profile reports two functions reused and one compiled.
`native.cache_retained_bytes` shows how many bytes remain after eviction.
This example limits the cache to 1 MiB. The default is 64 MiB.
Only use cache files you trust. On Linux and macOS you can also run
`export GILT_PROOF_CACHE="$(mktemp -d)"` before both commands. Use an
absolute path to a directory you own with mode 0700. Anyone who can
write there can supply proof results. Check `proof.persistent_hits` for
reused solver answers. Unset both cache variables for a clean build.

The standalone direct backend accepts up to 256 functions. Bodies, contracts
and examples can call functions declared later. Entry numbers follow source
order and skip tests. For example, `choose` is entry 0 and `second` is entry 1:

```gilt
fn choose(x: u8, y: u8) -> u8
    ensures result == second(y, x);
{
    second(y, x)
}

test first { choose(3, 7) == 3 }

fn second(x: u8, y: u8) -> u8 { y }
```

With a reviewed source baseline, moving `second` above `choose` fails the
baseline check. A JSON baseline matches functions by name, so it allows
that move. The move makes `second` entry 0. Both formats protect the order
of parameters and contract clauses.

Arguments and results can be `bool`, `u8`, `u64`, `Option<T>` or
`Result<T,E>`. Each payload can use any of the three scalar types. The body
can use nested calls, literals, comparisons, `!`, `if`, `&&`, `||` and checked arithmetic
with `+`, `-`, `*`, `/` and `%`.

For scalar parameters and results, use `decreases n;` with a `u8` or `u64`
parameter. Put the single recursive call in one branch of the outer `if`
as the entire branch expression. The compiler proves that `n` decreases.
The executable evaluates all arguments before replacing any of them,
checks the decrease and reuses the stack frame.

```sh
cp examples/tail.gilt swap.gilt
second/gilt-driver build swap.gilt --baseline examples/tail.gilt --backend direct --out swap
printf '0 1000000 10 20\n0 1000001 10 20\n' | (ulimit -s 256 && exec swap/program)
```

The even count returns `10` and the odd count returns `20` on a 256 KiB stack.

### Build and run the transfer policy

On Linux x86-64, start with the installed stage at `second` and the two
reviewed files under `examples`. Use a new output directory. This workflow
needs Z3 and `sha256sum` on the system search path.
It needs no Rust, Cargo, Python, Node or external native build tools.

```sh
second/gilt-driver prove examples/transfer.gilt --baseline examples/transfer.contracts.json
second/gilt-driver samples examples/transfer.gilt
second/gilt-driver build examples/transfer.gilt --baseline examples/transfer.contracts.json \
  --backend direct --out direct-transfer
printf '0 100 20 30 1\n1 100 20 30 1\n2 100 20 30 1\n3 100 20 30 1\n' | direct-transfer/program
```

Each line selects `can_transfer`, `debit`, `credit` or `transfer_laws`
by index, followed by the sender balance, recipient balance, amount and
authorization flag. Expect `1`, `70`, `50` and `1` on separate lines.
Set the flag to `0` to deny the transfer and keep both balances unchanged.

The `samples` command runs the seven named examples without Z3. Expect
`examples passed: 7`. A failed example exits with status 1 and reports
the test name and byte range.

To prove the file, put `z3` on `PATH` or set `GILT_Z3`
to its executable, then run:

```sh
second/gilt-driver prove examples/transfer.gilt --baseline examples/transfer.contracts.json --json
second/gilt-driver prove examples/broken.gilt --json
```

The first command checks the reviewed contracts and reports 15 solver
checks. The second exits with status 1 after replaying `x=255` and
identifies `(x + 1)` as the failing expression. The driver checks the Z3
version in both output modes and replays each reported counterexample.
A timeout, `unknown` answer, malformed reply or failed replay leaves
the proof `incomplete` with exit status 2. An `inconclusive` function
has no confirmed counterexample. The kernel must allow `pidfd_open` so the driver can
enforce timeouts for Z3 and hashing.

JSON reports use the system `sha256sum` to hash the source, the optional
baseline and each SMT batch sent to Z3. `solver_queries` counts function
proof queries and model requests. `solver_checks` on success also counts
named examples. The first command checks four functions and seven examples.

For a new contract review, run `second/gilt-driver baseline
examples/transfer.gilt --out proposed.json`. The driver proves the
source and checks the examples before creating the file. A failed or
incomplete proof leaves the path unused. Review the proposed contracts
before accepting them and keep the accepted file fixed during repairs.

To build and run a native C executable:

```sh
second/gilt-driver build examples/transfer.gilt --baseline examples/transfer.contracts.json --out app --json
printf '0 10 0 10 1\n0 10 0 11 1\n' | app/program
```

The program prints `1` and `0`. The sender can transfer the full balance
but cannot send one unit more. The driver uses `CC` or `gcc` and publishes
`program`, `program.c` and `build.json` in a new directory after proof and
startup. Startup runs named examples with empty input. The report keeps
`execution` and `translation_validation` at `not-run`.

To publish the native executable and JavaScript module together, put `node`
on `PATH` and repeat `--target`:

```sh
second/gilt-driver build examples/transfer.gilt --baseline examples/transfer.contracts.json --target native --target web --out release --json
```

The driver checks both outputs before it creates `release`. If either check
fails, it leaves any existing directory untouched. After source proof,
the JSON failure report lists each attempted target and its startup
result in `attempts`. A successful build publishes `release/build.json`.
It records each artifact's hash, backend, startup, replay, execution and
translation validation results. Use `--target all` to include Wasm or
`--target all --emit module` for just the two modules. Omit `--backend`
for groups. Required translation validation rejects the whole group because
the checker accepts only a native direct executable.

To publish a JavaScript module with the installed driver, put `node` on
`PATH` and choose a new output directory:

```sh
second/gilt-driver build examples/transfer.gilt --baseline examples/transfer.contracts.json --target web --out web-app --json
node --input-type=module <<'JS'
import {can_transfer} from './web-app/program.mjs';
console.log(can_transfer(10n, 0n, 10n, true));
console.log(can_transfer(10n, 0n, 11n, true));
JS
```

The caller prints `true` and `false`. The driver uses `gilt-js-v2` for
arguments and return values. Use a Boolean for `bool`, a Number for
integers through 32 bits and a BigInt for 64-bit integers. Type aliases
follow the same rules. The installed driver accepts `Option`
and `Result` pairs with `bool`, `u8` or `u64` payloads. Use `[0, 0n]` for `None`.
The driver proves the source and runs the module's named examples in Node
before publishing `program.mjs` and `build.json` together. The report
records startup separately. The caller above runs after publication, so
`execution` and `translation_validation` remain `not-run`.

The installed web driver checks integer arithmetic and conversions at
the declared width. For example, `convert<i16>(x) + 1` can return 128
for `x: i8` equal to 127. `convert<i16>(x + 1)` overflows before the
conversion. To check the JavaScript argument and result types, review the
signatures and contracts in `scripts/release_integers.gilt`. Keep that
file fixed and build a working copy:

```sh
cp scripts/release_integers.gilt candidate.gilt
second/gilt-driver build candidate.gilt --baseline scripts/release_integers.gilt --target web --out integers
node --input-type=module <<'JS'
import {id_i32, id_u32, id_i64} from './integers/program.mjs';
console.log(id_i32(-2147483648), id_u32(4294967295), id_i64(-1n));
JS
```

The caller prints `-2147483648 4294967295 -1n`.

For Wasm, put `clang` with Wasm multivalue support, `wasm-ld` and Node.js
on `PATH`. Both compilers reject functions with `requires` and exports
with more than 1000 parameter slots. The installed driver also rejects
`string` signatures that `gilt build --target wasm` accepts. It proves
the source and uses Node's `WebAssembly.validate` to check the linked
module before publishing `program.wasm` and `build.json`. Validation
does not run the module. Check the exports in a separate host:

```sh
second/gilt-driver build examples/transfer.gilt --baseline examples/transfer.contracts.json --target wasm --out wasm-app --json
node --input-type=module <<'JS'
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
const {instance} = await WebAssembly.instantiate(readFileSync('wasm-app/program.wasm'));
assert.equal(instance.exports.can_transfer(10n, 0n, 10n, 1), 1);
assert.equal(instance.exports.can_transfer(10n, 0n, 11n, 1), 0);
JS
```

These calls check the balance limit and one amount above it. The build
report records `startup`, `execution` and `translation_validation` as
`not-run`. The host calls leave that report unchanged.

On Linux x86-64, use `--backend direct` to build without a C compiler or
linker. The driver still needs Z3 and the system `sha256sum`.

```sh
second/gilt-driver build examples/transfer.gilt --baseline examples/transfer.contracts.json --backend direct --out direct-app --json
printf '0 10 0 10 1\n0 10 0 11 1\n' | direct-app/program
```

The program prints `1` and `0`. The directory contains `program` and
`build.json`. Check the artifact's `backend` for `direct` and `abi` for
`x86_64-linux`. Startup checks that the program accepts empty input.
Run `second/gilt-driver samples examples/transfer.gilt` separately to
check the named examples. If direct compilation fails, the driver stops
without trying the C compiler.

The driver checks for pending `SIGINT`, `SIGTERM` and `SIGHUP` after
closing the staged files. A pending signal cancels the build and removes
the staging directory. If none is pending, the driver commits to the
rename and blocks those signals through exit. It reports the rename
result even if a signal arrives during publication.

For one call-free Boolean function, set `GILT_REPLAY_PRODUCER_SHA256` to the
reviewed compiler digest and add `--require-replay proof.json`. The driver
checks the certificate against the source and baseline it proved before
compiling. `--replay-timeout-ms` defaults to 10000 and accepts 0 through
60000. A timeout or mismatch blocks publication.
If you set `GILT_REPLAY_CHECKER`, use an absolute path to an executable
identical to the running `gilt-driver`. The driver checks the bytes and
runs replay in the current installation. In a failed JSON build report,
inspect `source_proof.diagnostics` for proof errors and `replay.error`
for certificate errors.

To format a single `.gilt` file without a shell, run:

```sh
second/gilt-driver fmt examples/transfer.gilt
second/gilt-driver fmt examples/transfer.gilt --check
```

The second command leaves the file untouched. It exits silently with status
0 if the file matches the standalone formatter and reports status 1 if it
needs formatting. The standalone formatter rejects comments and symbolic
links.

To create a project and check it from a subdirectory, run:

```sh
second/gilt-driver init demo
(cd demo/src && ../../second/gilt-driver check --jsonl)
second/gilt-driver check demo/src/main.gilt --edition 1
```

The project check finds the nearest `gilt.json` up to the repository
boundary. It checks `.gilt` files in the manifest's source
paths. Expect a result for `src/main.gilt` and a final summary with exit 0.
The last command checks only the selected file. Both checks cover types
without running examples or enumerating inputs. For JSON output, run
`second/gilt-driver check --json demo/src/main.gilt`.

To check the contract on all 256 byte values, put `--json` after the file:

```sh
second/gilt-driver check demo/src/main.gilt --json
```

Expect `matches_byte` to report `verified` and `tests_passed` to be zero.
The installed `gilt check FILE` and `gilt-driver check FILE` enumerate
`bool`, `u8`, `i8`, `u16`, `i16`, `Option<bool>` and `Option<u8>` inputs. The limit is
65,536 combinations per function before preconditions. A larger domain
or an unsupported input type gives an
`inconclusive` result and a nonzero exit status.

Save this function as `optional.gilt`:

```gilt
fn identity(x: Option<u8>) -> Option<u8>
    ensures match x {
        None => match result { None => true, Some(v) => false },
        Some(n) => match result { None => false, Some(v) => n == v }
    };
{ x }
```

Run `second/gilt-driver check optional.gilt --json`. The function admits
all 257 inputs. The contract checks that `None` stays `None` and every
`Some` keeps its byte. Replace both occurrences of `Option<u8>` with
`Option<bool>` and run the command again. The same contract now checks
`None`, `Some(false)` and `Some(true)`.

For `Result`, add the two payload counts. Save this as `reply.gilt`:

```gilt
fn reply(x: Result<bool, bool>) -> Result<bool, bool> { x }
```

Run `second/gilt-driver check reply.gilt --json`. The checker visits
`Ok(false)`, `Ok(true)`, `Err(false)` and `Err(true)` in order.
Replacing both `bool` payloads in each type with `i8` gives 512 inputs.
Each case starts at -128 and ends at 127.

To see the first failing input, replace the function with:

```gilt
fn reply(x: Result<i8, u8>) -> bool ensures result; { false }
```

Run `second/gilt-driver exhaustive reply.gilt --json`. The counterexample
is `{"x":{"case":"Ok","payload":"-128"}}`. CLI v2 uses decimal strings
for counterexample integers in JSON and JSONL. The original
`second/gilt-driver check reply.gilt --json` reports `-128` as a number.

Run the same exhaustive check and the file's named examples together:

```sh
second/gilt-driver test demo/src/main.gilt --json
second/gilt-driver test demo/src/main.gilt --json
```

Both commands check 256 inputs and count `seven` as one passing test.
They skip the separate trusted examples. A passing test cannot clear a
failed or inconclusive function result. Adding a selector or `--jsonl`
switches to project examples without exhaustive verification.

Run named examples in the same project:

```sh
second/gilt-driver test demo --list
second/gilt-driver test demo --exact src/main.gilt::seven --jsonl
```

Expect one selected candidate and three trusted examples. `--exact` and
`--filter` apply only to candidate examples. If a run fails, use
`second/gilt-driver test demo --failed` to retry the failures after a fix.
The driver distinguishes trusted and candidate examples with the same name.
Listing examples or interrupting a run preserves the previous failure list.

With Z3 installed, verify the project or a single manifest source:

```sh
second/gilt-driver verify demo --jsonl
second/gilt-driver verify demo/src/main.gilt --jsonl
```

The first command reports `project` scope. The second reports `selection`.
Check the file IDs and require a final summary with exit 0. Both commands
check formatting, types, lint, examples and proofs. If Git tracks the
reviewed project, add `--trusted-ref` with the reviewed commit ID. Check
the reported tree ID before accepting the result. The driver rejects
changes to the manifest, contract map or selected trusted examples.
An incomplete project proof exits with status 3. Check the diagnostic
for an unknown solver answer, a timeout or a tool failure. When the driver
knows the obligation, it reports the function and source expression.

On Linux x86-64, build one program by its exact project-relative ID:

```sh
(cd demo && ../second/gilt-driver build --source src/main.gilt --backend direct --out app --json)
printf '0 7\n' | demo/app/program
```

The program prints `1`. The driver verifies every project source before
publishing `app`. A failed proof in another file blocks the build and
leaves any existing output intact. In `app/build.json`, check the `scope`
and `source` rows in `verification.results`. `project_inputs` lists the
SHA-256 digests of the manifest, contracts, trusted examples and sources
that the driver read. Use `--trusted-ref REF` to pin the reviewed inputs.
Project builds use the manifest contract map and reject `--baseline`.
`--require-replay` requires a single project source.

`prove` checks signatures and contracts against the JSON snapshot and asks
Z3 to prove the source. `build` repeats that check. The four replies check
one input to the executable. They do not prove the generated code correct.

`samples` runs the seven named examples without Z3. It checks the calls in
the examples and reports a failed test's name and expression byte range.

Run `gilt samples examples/inventory_item.gilt` or
`stage/gilt-driver samples examples/inventory_item.gilt`.
This example checks that `Item { count: item.count + 1, ..item }` keeps the
SKU and leaves the original count unchanged. Project `check` checks record
types and project `test` runs examples. With the production compiler,
run `gilt prove examples/inventory_item.gilt`
to find the overflow at count 255. Exhaustive checks count all field
combinations before applying preconditions. The `u64` SKU alone exceeds
the 65,536 input limit. The standalone compiler supports `fmt`, `samples`,
project `check` and project `test` for records with integer, Boolean and
nested record fields. Standalone proofs and ABI v1 do not support records.

### Run functions with a standalone stage

Use a separate reviewed source file to protect example expressions too.

```sh
cat > reviewed.gilt <<'EOF'
fn above(x:u64,limit:u64)->bool ensures result==(x>limit); {x>limit}
fn high(x:u64)->bool ensures result==(x>4294967296); {above(x,4294967296)}
fn copy(x:Option<u8>)->Option<u8> { match x { None=>None, Some(n)=>Some(n) } }
fn keep(x:Result<u64,u8>)->Result<u64,u8> { match x { Ok(n)=>Ok(n), Err(e)=>Err(e) } }
EOF
cp reviewed.gilt high.gilt
gilt build high.gilt --baseline reviewed.gilt --backend direct --out high
printf '0 4294967296 4294967296\n1 4294967297\n' | high/program
printf '2 0 0\n2 1 0\n2 1 255\n' | high/program
printf '3 0 4294967297\n3 1 255\n' | high/program
```

Start each record with the function's zero-based declaration index, then
give its arguments in order. Tests take no index. Here `above` prints `0`
for equal values and `high` prints `1` for the next larger value.
`copy` returns `0 0`, `1 0` and `1 255` on separate lines. The first
number is the tag and the second is the payload. `None` requires a zero
payload. `Some(0)` has tag 1, so it remains distinct from `None`.
`keep` returns `0 4294967297` for `Ok(4294967297)` and `1 255` for
`Err(255)`. It rejects `3 1 256` because the error must fit in a byte.

Separate unsigned decimal tokens with ASCII whitespace. A leading `+` is
optional. Use `0` or `1` for booleans. Each function's argument count
determines where the next record starts. EOF between records exits with
status 0. An unknown index, malformed or out-of-range value, missing
argument or failed precondition stops the program with status 4. Earlier
replies remain on stdout. The failing record produces no reply.

The executable checks `requires` in source order before it runs the body,
even after proof. You can guard a division with an earlier clause.
Preconditions use signed mathematical integers. For `x: u64`, `x - 1`
can be negative and `x + 1` can exceed `u64`. Function arguments must
still fit the declared parameter types. The body checks each operation
against its unsigned type.

```sh
echo 'fn ratio(x:u64)->u64 requires x!=0; requires (x+1)/x>=1; {100/x}' > ratio-review.gilt
cp ratio-review.gilt ratio.gilt
gilt build ratio.gilt --baseline ratio-review.gilt --backend direct --out ratio
printf '0 18446744073709551615\n0 0\n' | ratio/program
```

The first record prints `0`. Its precondition adds one to the largest
`u64` without wrapping. The second record fails the first precondition
and exits with status 4 before dividing by zero.

`if` evaluates only the selected branch. `&&` and `||` skip the right
operand when the left operand determines the result. For example:

```sh
echo 'fn divides(x:u8)->bool ensures result==(x!=0 && 100%x==0); {x!=0 && 100%x==0}' > divides-review.gilt
cp divides-review.gilt divides.gilt
gilt build divides.gilt --baseline divides-review.gilt --backend direct --out divides
printf '0 0\n0 4\n0 3\n' | divides/program
```

The program prints `0`, `1` and `0`. At zero it skips the remainder.
The build rejects reachable overflow, underflow and division or remainder
by zero. The executable retains these checks and exits with status 3 if
one fails. Contract arithmetic uses mathematical integers, so `x+1>x`
holds even at the maximum `u64` value.

The initial C bootstrap and C
rebuilds need GCC. An installed Linux x86-64 stage can rebuild without
GCC with `rebuild NEW_DIRECTORY --backend direct`.

To move a stage to another Linux x86-64 host, copy the whole directory
and preserve executable permissions. Run `second/gilt-driver build --list-targets`
at the destination. Both `build` and `runtime` find `sha256sum` on the
system search path returned by `getconf PATH`, even when `PATH` is empty.
`obligation` replay looks up `sha256sum` on `PATH`.

Standalone `build` and `runtime` write `build.json` with the source,
baseline and artifact digests. When present, `compiler_sha256` hashes the
stage's component checksum list.
`source_proof.status: passed` covers the source under the reviewed contracts.
Single-file builds include named examples in the source proof.
`startup: passed` means the native program accepted empty input or Node
loaded the module. C and web startup run the named examples. Direct startup
does not execute them. Wasm and `runtime` artifacts skip
startup. `runtime` also skips source proof. By default, `execution` and
`translation_validation` both read `not-run`.

To require independent validation, set `GILT_TRANSLATION_CHECKER` to the
absolute path of a reviewed production gilt executable. The installed
driver calls its `validate-translation` command on the staged source and
executable. The destination needs no Rust toolchain.

```sh
echo 'fn echo(x: u8) -> u8 ensures result == x; { x }' > reviewed.gilt
cp reviewed.gilt single.gilt
export GILT_TRANSLATION_CHECKER="$(command -v gilt)"
second/gilt-driver build single.gilt --baseline reviewed.gilt --backend direct \
  --require-translation-validation --translation-timeout-ms 10000 --out standalone-app
```

This check supports one Linux x86-64 direct executable with one function,
one `u8` parameter, no preconditions and a `u8` or `bool` result. The driver
accepts the canonical `linux-x86-64-u8-v1` report only when both digests
match and all 256 inputs pass without arithmetic traps. The checker simulates
one decimal request per process, `0 <u8>` followed by LF and EOF. It trusts
the source parser, type checker, evaluator, instruction decoder and fixed
I/O routines with successful reads and full writes. See `protocol` and
`translation_trust` in the artifact. `execution` stays `not-run`.

The timeout defaults to 10000 ms and accepts 0 through 60000. Zero expires
immediately. A missing checker, timeout, mismatch, incomplete report or
unsupported target combination blocks publication. For a failed check,
`--json` includes the checker's output in `checker_output`.

Keep a trusted copy of `standalone-app/build.json`. Copy the `sha256`
value for `program` into `digest` when prompted. Check the bytes before
running the program, even if it still starts.

```sh
printf 'Trusted SHA-256 for program: '
read -r digest &&
  printf '%s  standalone-app/program\n' "$digest" | sha256sum --check - &&
  printf '0 255\n' | standalone-app/program
```

The program should print `255`. A match ties the bytes to the report.
Replacing both the report and the executable defeats this check.

For a single function without `requires`, the production compiler
accepts one or more parameters and a result of
type `bool`, `u8` or `u64`. It supports comparisons, `!`, `if`, `&&`, `||`
and checked `+`, `-`, `*`, `/` and `%` at either integer width. It rejects
a build if any input can cause overflow, underflow, division by zero or
remainder by zero.

```sh
echo 'fn digit(x: u64) -> u64 ensures result < 10; { x % 10 }' > digit.gilt
gilt baseline digit.gilt --out digit.json
gilt build digit.gilt --baseline digit.json --backend direct --out digit-app
printf '0 18446744073709551615\n' | digit-app/program
```

The runner prints `5` for the largest `u64`. It exits with status 3 if
a runtime arithmetic check fails.

Only the selected branch executes. Here `&&` skips the division when
`x` is zero. The runner reads and writes booleans as `0` or `1`.

```sh
echo 'fn guarded(x: u8) -> bool ensures result == (x != 0); { x != 0 && x / x == 1 }' > guarded.gilt
gilt baseline guarded.gilt --out guarded.json
gilt build guarded.gilt --baseline guarded.json --backend direct --out guarded-app
printf '0 0\n0 7\n' | guarded-app/program
```

The runner prints `0` then `1`. Reversing the operands of `&&` makes
the proof fail for `x = 0`.

The direct backend supports tail recursion in a single scalar function
without `requires` or conversions. The measure must be unsigned. Other
parameters and the result can be signed.

```sh
cat > swap.gilt <<'EOF'
fn swap(n: u32, a: i64, b: i64) -> i64
    ensures result == if n % 2 == 0 { a } else { b };
    decreases n;
{
    if n == 0 { a } else { swap(n - 1, b, a) }
}
EOF
gilt baseline swap.gilt --out swap.json
gilt build swap.gilt --baseline swap.json --backend direct --out swap-app
printf '0 1000000 -10 20\n0 1000001 -10 20\n' | (ulimit -s 256 && exec swap-app/program)
```

The runner prints `-10` then `20`. Each call evaluates both sides of the
swap before updating either parameter. The stack stays within 256 KiB for
both inputs. If you replace `n - 1` with `n`, the build fails the
`decreases` check against the same baseline.

### Declare standard output

With the Cargo compiler, declare the output service at the start of the
program. The import applies to nested blocks in that program.

```sh
cat > ready.gilt <<'EOF'
program {
    import std.v1.output;
    fn count() { output.print(42); }
    fn report() { output.write("count: "); count(); }
    report();
}
EOF
gilt runtime ready.gilt --out ready
./ready/program
```

The build report lists `std.v1.output` in `imports`. Running the executable
prints `count: 42` followed by a newline. Both calls accept unsigned numbers
and printable ASCII literals. Removing the import rejects both calls.
Pure expressions, contracts and tests cannot use them.

Declare up to 64 helpers before the program statements. A helper takes no
parameters and can call earlier helpers, use `if` and `assert`, and write
through `output`. With `--verify`, gilt checks each called helper for all
numeric arguments. A baseline protects helper definitions and calls.

The report lists `stdout` in `required_services` because `report()` uses
output. Both native backends check the stdout descriptor for write
access before the first statement. Conditional calls count even when the
branch does not run. Remove `report();` and rebuild in a new directory to
see an empty list. The direct backend supports `output.print` and
`output.write` in the program body. Use the C backend for helper calls.
Modules and shared libraries reject calls that need this check.

The check does not sandbox the process or prove that a write succeeds. Legacy `print`
and `write` still work without imports. Use those forms with the standalone
compiler.

### Read a bounded byte record

Save this as `record.gilt` and use the Cargo compiler with the native C
backend. The program accepts a record of up to four bytes. A shorter
record ends at EOF.

```gilt
program {
    import std.v1.stream;
    bytes data[4];
    let part = stream.read(data,0,4);
    assert(part.ok || part.eof);
    let sent = stream.write(data,0,part.count);
    assert(sent.ok);
    let flushed = stream.flush();
    assert(flushed.ok);
    let done = stream.close();
    assert(done.ok);
}
```

```sh
gilt runtime record.gilt --out record
printf abc | ./record/program
```

The program writes `abc`. The read reports `eof` with `count == 3`.
An empty pipe returns EOF with zero bytes. A request for zero bytes
succeeds without reading. The runtime treats the bytes as raw data.

The arguments are a fixed byte array, a starting offset and a byte count.
An invalid range returns `size_limit`. Each call continues after a short
transfer until it fills the request or reports `eof`, `interrupted`,
`zero_progress` for a stalled write, `permission_denied` for `EACCES` or
`EPERM`, `timeout` for `ETIMEDOUT`, or `host_error` for other failures,
including a broken pipe. The byte limit does not set a deadline.

Check `count` before retrying. It includes all bytes transferred by this
call. `offset` is the starting offset plus `count`. The flags `stdin`,
`stdout` and `stderr` identify the stream. `read`, `write`, `flush` and
`close` identify the operation. For example, if a write fails to flush
earlier buffered output, `flush` is true and `count` is zero. To write to
stderr, use `stream.write_error` and `stream.flush_error`.

The service owns one duplicate descriptor per required stream. Use
`stream.close_input()` for stdin, `stream.close()` for stdout and
`stream.close_error()` for stderr. Closing an output flushes it first.
The service attempts one close even if the flush fails and reports the
first failure. A failed close consumes the handle. Later calls return
`closed` without touching the host. Legacy output and diagnostics keep
their original descriptors. Process exit releases any remaining handles.

The build report lists the standard streams the program uses. The runtime
checks access before the first statement. Stream calls require `let` and
cannot run in helpers, input readers or task scopes. Source verification
and task tracing reject these calls.

### Prepare a message once and write it twice

Save this as `message.gilt`. Use the Cargo compiler on Linux.

```gilt
program {
    import std.v1.store;
    import std.v1.stream;
    bytes prefix[1];
    prefix[0] = 35;
    let b = store.create(5);
    assert(b.ok);
    let start = store.append(b,prefix,0,1);
    assert(start.ok);
    let number = store.decimal(b,42);
    assert(number.ok);
    let color = store.hex(b,10);
    assert(color.ok);
    let end = store.seal(b);
    assert(end.ok);
    let first = stream.write(b,0,end.count);
    assert(first.ok);
    let second = stream.write(b,0,end.count);
    assert(second.ok);
    let done = store.release(b);
    assert(done.ok);
}
```

```sh
gilt runtime message.gilt --backend c --out message
./message/program
```

The program writes `#420a#420a` without a newline. Each write starts at
the supplied offset. `stream.write` and `stream.write_error` accept a
sealed owner, a byte offset and a length. They return the usual stream
outcome. `invalid_state` means the owner is unsealed or no longer live.

`store.create(capacity)` reserves one handle, one allocation and the
requested bytes until release. A zero capacity is valid. `size_limit`
means the size or budget refused the request. `host_error` means the host
could not allocate the storage or register cleanup. Test `ok` before use.
The owner cannot be copied or reassigned.

On Linux, `store.memfd(capacity)` creates an anonymous memory file with
the same owner and operations. It reserves one handle, one allocation and
the capacity plus `min(capacity,65536)` pending bytes. The runtime uses
the extra space to batch appends and read sealed ranges. The build report
lists both `memfd` and `store`. A host that cannot create a sealable file
returns `host_error`.

An append that fails to flush the buffer returns `host_error` and keeps
the previous bytes and count. `store.seal` flushes the remaining bytes and
asks Linux to prevent writes and size changes. If this first seal fails,
the runtime closes the file and releases the owner. Check `ok` before
trying to replay the message.

`store.append` copies a range of a fixed `bytes` array. The last two
arguments give its offset and length. `store.decimal` appends an unsigned
base-ten number. `store.hex` appends two lowercase digits for a value
through 255. Check `ok` on every operation. `count` gives the total message
length. An invalid range, byte or capacity returns `size_limit` and leaves
the message unchanged. After sealing, another seal or append returns
`invalid_state`. Release accepts a live owner before or after sealing.
Later operations return `invalid_state`. The runtime also frees live
storage at block exit and on runtime failure.

The native build report lists `store` under `required_services` and the
shared budgets under `io_limits`. A write reserves one transfer and the
range length in pending bytes in addition to the live capacity. The
default allocation limit allows one live store. No external library is
required. Keep store calls in serial code outside readers and task scopes.
Source verification, task tracing and the standalone compiler reject them.

### Decode UTF-8 across reads

Save this as `scalars.gilt`. The one-byte limit forces every multibyte
sequence to span several reads.

```gilt
program {
    import std.v1.stream;
    let points[1];
    while 1 {
        let part = stream.read_utf8(points,1);
        if part.eof { return; }
        if part.invalid_data {
            write("Invalid UTF-8 at byte ");
            print(part.offset);
            return;
        }
        assert(part.ok);
        if part.scalars { print(points[0]); }
    }
}
```

```sh
gilt runtime scalars.gilt --out scalars
printf 'Aé' | ./scalars/program
```

The program prints `65` and `233` on separate lines. Each call reads
once, up to the byte limit or 4096 bytes, whichever is smaller. A zero
limit succeeds without reading. A limit larger than the fixed numeric
array returns `size_limit`. Use only the first `scalars` entries. The
decoder carries an incomplete sequence across calls, even after an
interruption. Continue until a positive request returns `eof`.

`count` includes all bytes read this call. `offset` counts bytes since
the start of stdin. On `invalid_data`, `offset` instead identifies the
first byte of the malformed sequence, starting at zero. `truncated` means
the input ended inside that sequence. The call reports any complete
scalars before the error. Further reads report the same error without
consuming input. A program that uses `stream.read_utf8` cannot also read
stdin with `stream.read` or `read_lists`.

### Read a bounded configuration file

Save this as `config.gilt`. Use the Cargo compiler with the native C
backend. The first command-line argument selects the file.

```gilt
program {
    import std.v1.file;
    bytes data[4];
    let r = file.read(1,data,4);
    if r.ok { print(r.count); return; }
    if r.missing { print(10); return; }
    if r.permission_denied { print(11); return; }
    if r.size_limit { print(12); return; }
    print(13);
}
```

```sh
gilt runtime config.gilt --out config
printf abcd > config/settings
./config/program config/settings
printf e >> config/settings
./config/program config/settings
```

The first run prints `4`. The second prints `12` because the file exceeds
the four-byte limit. An empty file succeeds even with a limit of zero.
The argument index must be a positive integer literal. A missing argument
or path returns `missing`. A limit larger than the fixed byte array returns
`size_limit` before the runtime opens the file.

Run `gilt runtime config.gilt --emit module --out web-config` to check
the target restriction. Expect `runtime-target` at `file.read` and no
output directory. `gilt build --target web` also rejects native file
calls. The editor checks imports without selecting a target. Removing
`import std.v1.file;` makes `gilt lsp` flag the first file call.

The `examples/reading` application shares a policy and JSON schemas
between a browser and a native host. The browser supplies bytes to the
policy adapter. In the source checkout, build the browser adapter with
Python 3, Node.js, Z3 and a standalone compiler:

```sh
scripts/dev build stage
GILT="$PWD/scripts/gilt-web" sh examples/reading/build-web.sh reading-web
```

The build checks the policy and JSON schemas against the reviewed baseline.
Import `makeReport` from `reading-web/browser.mjs` to process the input bytes.
The native adapter still uses the Cargo compiler.

After reviewing `config.gilt` and the resulting `config/build.json`, keep
that report separate. Run `gilt runtime config.gilt --review config/build.json
--out checked-config` to check the exact source, compiler, ABI, backend,
proof settings, services and I/O limits before publishing another executable.
Changing the read limit or switching to replacement requires a new review.
The check does not prove file behavior. The reported limits apply to the
compiler-built executable, not to a separate compilation of the C source.

The `file_read` service opens one regular file read-only, fills at most
the requested number of bytes and checks for one extra byte at the limit.
It closes the descriptor before returning. The host resolves paths and
symbolic links with the process's permissions. The call provides no
sandbox or snapshot of concurrent writes.

To process a stable file in chunks, save this as `chunks.gilt` and run
`gilt runtime chunks.gilt --out chunks` followed by
`./chunks/program config/settings`. It prints the total byte count.

```gilt
program {
    import std.v1.file;
    bytes data[64];
    let pos = 0;
    let more = 1;
    while more {
        let r = file.read_at(1,data,pos,64);
        assert(r.ok);
        pos = r.offset;
        more = r.count == 64;
    }
    print(pos);
}
```

Each call reopens the path and fills the buffer starting at index zero.
The offset is the next absolute file position. A successful short read
means EOF. An exact multiple of 64 needs a final zero-byte read.

The native C runtime reserves resources before it starts a file or HTTP
transfer. If the reservation fails, the call returns `size_limit` with
zero bytes transferred. To try a smaller budget with the example above:

```sh
gcc -DGILT_IO_PENDING_BYTES=3 config/program.c -o config/small
printf abcd > config/settings
./config/small config/settings
```

This prints `12` before opening the file. The four-byte request exceeds
the three-byte budget even if the file is empty.

| C build setting | Default | What each call reserves |
| --- | --- | --- |
| `GILT_IO_HANDLES` | 2 | One descriptor for a file read or a live TCP connection, two for staged output, or one HTTP client handle |
| `GILT_IO_ALLOCATIONS` | 1 | One staging path for output or one client object for HTTP |
| `GILT_IO_PENDING_BYTES` | `UINT64_MAX` | The requested file or TCP byte count or the sum of the HTTP header and decoded body limits |
| `GILT_IO_TRANSFERS` | 1 | One slot until the operation finishes cleanup |

These settings cover resources owned by the file, TCP and HTTP services.
They exclude caller buffers, standard streams and allocations and sockets
internal to libcurl. A failed operation releases its reservation before
returning.

Use the first `count` bytes only after checking `ok`. On failure, `count`
and `offset` give the number of bytes copied. The flags `open`, `read`
and `close` identify the first operation that failed. Other errors include
`interrupted`, `timeout` and `host_error`. File reads follow the same
execution and verification restrictions as standard stream calls.

### Create or replace a report

Save this as `report.gilt` and use the native C backend. Validate the
report before calling `file.replace`. This example writes `OK` and a
newline to the path in argument 1.

```gilt
program {
    import std.v1.file;
    bytes data[3];
    data[0] = 79; data[1] = 75; data[2] = 10;
    let r = file.replace(1,data,3);
    if r.ok { print(r.count); return; }
    if r.published { print(12); return; }
    if r.uncertain { print(11); return; }
    print(10);
}
```

```sh
gilt runtime report.gilt --out report
printf old > report/latest
./report/program report/latest
cat report/latest
```

The program prints `3` and `cat` prints `OK`. The `file_replace` service
can also publish a new file. To require an unused name, call
`file.create(1,data,3)` instead. The `file_create` service returns
`exists` if another file already has that name.

Both calls check the length against the array, write to a private file
in the destination directory, sync it and close it. Short writes continue
until complete. `count` and `offset` measure bytes staged, even on failure.
Check `open`, `write`, `flush`, `close` or `commit` for the failed operation.
An interruption or `zero_progress` stops the write. Before publication,
failure leaves the previous report intact. The example prints `10` in
that case.

Use a trusted, stable directory on a local POSIX filesystem that supports
atomic rename for replacement, hard links for creation and directory
`fsync`. Replacement changes the directory entry, including a final
symlink, and does not preserve old permissions.

Inspect the destination before retrying an `uncertain` result:

- If `rename` reports an I/O error (`EIO`), the runtime cannot tell
  whether the replacement took effect. `published` is false and the
  example prints `11`. The destination may already contain the new bytes.
- If staging file removal after creation, directory sync or directory
  close fails after publication, `published` is true. The new bytes became
  visible, but the runtime cannot confirm crash durability. The example
  prints `12`.

A crash or failed cleanup can leave a staging file.
Both calls have the same execution and verification restrictions as
`file.read`.

### Use one monotonic deadline

Use the Cargo compiler and the native C backend. This program gives two
stages a shared one-second budget.

```sh
cat > deadline.gilt <<'EOF'
program {
    import std.v1.clock;
    import std.v1.output;
    let end = clock.deadline_ns(1000000000);
    let first = clock.remaining_ns(end);
    let timestamp = clock.wall_ns();
    output.print(timestamp);
    let second = clock.remaining_ns(end);
    assert(second <= first);
    output.print(second);
}
EOF
gilt runtime deadline.gilt --backend c --out deadline
./deadline/program
```

The first line gives nanoseconds since 1970-01-01 00:00:00 UTC. The second
gives the remaining nanoseconds, or zero once the deadline expires. The
assertion checks that the budget did not grow between readings. Each stage
must check its remaining budget. A deadline alone cannot interrupt work.

`clock.monotonic_ns()` reads the host's monotonic clock. Subtract two
readings to measure elapsed time. Its origin is host-specific. Adjusting
wall time cannot extend a deadline. Both clocks preserve nanoseconds, but
the host's resolution can be coarser. Consecutive readings can match.

Before the first statement, the runtime reads each clock the program uses
and discards the sample. Deadlines require only the monotonic clock.
If a required clock is unavailable, the program exits before writing output.

Bind each clock call with `let`. A failed clock read, a timestamp before the Unix epoch or
arithmetic outside `u64` stops the program with status 2. Pass the sampled
time to a pure policy as a `u64` parameter. Clock calls themselves are
outside `--verify` and the direct backend.

### Send bytes over plaintext TCP

Use the Cargo compiler on Linux with the native C backend. Save this as
`send.gilt`. It sends up to 64 bytes after stdin reaches EOF or fills the array.

```gilt
program {
    import std.v1.clock;
    import std.v1.stream;
    import std.v1.tcp;
    import std.v1.output;
    bytes data[64];
    let input = stream.read(data,0,64);
    assert(input.ok || input.eof);
    let end = clock.deadline_ns(1000000000);
    let peer = tcp.connect(1,arg(2),end);
    assert(peer.ok);
    let until = clock.deadline_ns(1000000000);
    let sent = tcp.write(peer,data,0,input.count,until);
    let done = tcp.close(peer);
    output.print(sent.count);
    assert(sent.ok && done.ok);
}
```

With a TCP receiver listening on `127.0.0.1:9000`, run:

```sh
gilt runtime send.gilt --backend c --out sender
printf 'hello' | sender/program 127.0.0.1 9000
```

The sender prints `5` if the local socket accepted all five bytes. Only
the receiver can confirm delivery. `tcp.connect` takes a literal argument
index starting at 1 for a numeric IPv4 or IPv6 address, a port in 1 through
65535 and a monotonic deadline. TCP provides no DNS, TLS or authentication.
The HTTP destination rules still apply to `http.get`.

Pass the connection binding, a fixed byte array or sealed store, a zero-based
offset, a byte count and a deadline to `tcp.write`. Short writes and interruptions share
that deadline. Check `count` even on failure. If the last write finishes
late, `timeout` can be true with the full byte count. A new call starts
at the offset you supply. The runtime never reconnects.

Check `ok` on each result. Failures distinguish `invalid_data` for an invalid
address, port or range, `refused`, `reset`, `timeout`, `zero_progress`,
`size_limit`, `closed` and `host_error`. Closing twice or using a failed
connection returns `closed`. The binding owns one handle until close or
block exit. Connect and write each reserve one transfer slot. Array writes
reserve the requested pending bytes. Store writes borrow bytes already
charged to the store. Neither call allocates a copy.

The build records `std.v1.tcp`, the `tcp` service and the I/O limits.
Use serial code outside input readers and task scopes. The installed
compiler, `--verify`, direct backend and task tracing do not support TCP.

### Replay a sealed message

Save this as `replay.gilt` and use the same receiver and build command
as above with `replay.gilt` in place of `send.gilt`. Run
`sender/program 127.0.0.1 9000`. The receiver should read `1234523412345`
on one connection.

```gilt
program {
    import std.v1.clock;
    import std.v1.store;
    import std.v1.tcp;
    let frame = store.create(5);
    assert(frame.ok);
    let added = store.decimal(frame,12345);
    assert(added.ok);
    let sealed = store.seal(frame);
    assert(sealed.ok);
    let end = clock.deadline_ns(1000000000);
    let peer = tcp.connect(1,arg(2),end);
    assert(peer.ok);
    let first = tcp.write(peer,frame,0,sealed.count,end);
    assert(first.ok);
    let middle = tcp.write(peer,frame,1,3,end);
    assert(middle.ok);
    let last = tcp.write(peer,frame,0,sealed.count,end);
    assert(last.ok);
    let done = tcp.close(peer);
    let freed = store.release(frame);
    assert(done.ok && freed.ok);
}
```

This example shares one deadline across the connection and all three
writes. A range must fit the sealed length. An empty range at the end
succeeds. An unsealed or released store or a range outside the message
returns `invalid_data` with `count` zero. A failed send leaves the message
intact. To resume on a usable connection, advance the offset by `count`
and subtract `count` from the requested length.

To run the example with a memory file, change the declaration to
`let frame = store.memfd(5);`. Expect the same bytes. Each `tcp.write`
starts Linux `sendfile` at the requested offset. If the kernel reports
an unsupported transfer, the runtime reads the unsent suffix in chunks
of at most 64 KiB and sends them on the same connection. Both paths use
the deadline you supplied. For a separate time limit per pass, call
`clock.deadline_ns` inside the loop before each write.

`sent.count` includes every byte the socket accepted locally.
`sent.sendfile_count` counts only those accepted through `sendfile`.
For a nonempty successful write, equal counts mean the entire range used
`sendfile`. To measure the buffered path alone, compile the generated C
with `-DGILT_DISABLE_SENDFILE` and check that `sent.sendfile_count` is zero.
Transport errors stop the write immediately.

### Fetch a bounded loopback response

Use the Cargo compiler with the native C backend and libcurl development
files with gzip support. Save this program as `fetch.gilt`.

```gilt
program {
    import std.v1.clock;
    import std.v1.http;
    import std.v1.output;
    bytes data[64];
    let end = clock.deadline_ns(2000000000);
    let r = http.get(1,data,64,4096,250,end);
    output.print(r.status);
    if r.ok { output.print(r.count); }
}
```

In an empty directory, run `printf 'OK' > reading` and
`python3 -m http.server 8080 --bind 127.0.0.1`. In another terminal, run:

```sh
gilt runtime fetch.gilt --backend c --out fetch
./fetch/program http://127.0.0.1:8080/reading
```

The program prints `200` and `2` on separate lines. Stop the server with
Ctrl+C. For cleartext HTTP, argument 1 must start with
`http://127.0.0.1:PORT/`.

For HTTPS, pass an explicit `https://` URL without embedded credentials.
Choose the URL from trusted configuration. The caller can select any HTTPS
host. The native client uses libcurl's default trust store and checks the
certificate and hostname before sending the GET. A failed check returns
`transport_error` with status zero. The client bypasses proxies, returns
redirects as `status_error` and never retries.

The call accepts up to 64 decoded bytes and 4096 header bytes, including
status lines and line endings. Connecting gets at most 250 milliseconds
within the shared two-second deadline. The client rounds remaining time
down to whole milliseconds. A zero connection or time budget returns
`timeout` before connecting.

`ok` requires a complete 2xx response. `count` measures bytes copied,
even on failure. Discard partial data. Check `status_error` for other
HTTP statuses, `transport_error` for failed connections or incomplete
transfers, and `invalid_data` for a rejected URL or malformed response.
`status` is zero until a status arrives. Other failures are `missing`
for an absent argument, `size_limit`, `timeout` and `host_error`.
This serial form cannot run inside a task scope. Both GET forms reject
input readers, task traces and verified programs.

### Cancel a scoped GET

With the same loopback server and commands, replace `fetch.gilt` with:

```gilt
program {
    import std.v1.clock;
    import std.v1.http;
    budget(65);
    buffer data[0,64] {
        buffer out[1,1] {
            out[0] = 42;
            let end = clock.deadline_ns(2000000000);
            scope(end) {
                http.get h(1,move(data),64,4096,250,end);
                cancel(h);
                let result = join(h,out);
                assert(result == 3);
            }
            print(out[0]);
        } else { assert(0); }
    } else { assert(0); }
}
```

The program prints `42`. Remove `cancel(h);` and change the assertion to
`assert(result == 1);` to print `79`, the first byte of `OK`.
The request owns `data` until cleanup. Only a successful join replaces
`out`. Cancellation wins until join accepts the response, even when
`let state = poll(h);` reports ready `2`. Poll reports `0` while running
and `3` while cancellation awaits cleanup. Join returns `3` for cancellation,
`4` for a limit, `5` for a failed request and `6` for a request timeout.
Expiry of the enclosing scope stops the program after cleanup.
Join handles the request result. At scope exit the runtime checks ready
GETs and immediate refusals before dispatching pending children. A limit or
failed request reports `failed` and a request timeout reports `expired`.
Either cancels unfinished siblings and exits with status 2.

The native C backend requires thread-safe libcurl with asynchronous DNS.
Scoped GETs use a separate pool of up to `GILT_TASK_WORKERS` host threads.
The pool accepts up to `GILT_TASK_QUEUE` waiting requests in arrival order.
A full queue returns `4`. The earlier request or scope deadline applies
even while queued. Cancellation removes a queued request or asks libcurl
to stop a running request at a progress callback.
The server can already have received the GET. The runtime never retries it.
Join and scope exit release storage and the `GILT_IO_TRANSFERS` slot
only after the request stops and libcurl finishes cleanup. The default is one
outstanding request. Each request also needs one handle, one allocation
and room for both byte limits in the pending I/O budget.

### Verify a split on either input

Use the Cargo compiler with the C backend. Save this as `split.gilt`:

```gilt
program {
    bytes a[8]; bytes b[8]; a[0]=65; b[0]=66;
    let flag=arg(1); let n=arg(2);
    if n>0 && n<8 {
        slice header=if flag { a[0,n] } else { b[0,n] } {
            slice tail=if flag { a[n,8-n] } else { b[n,8-n] } {
                tail[0]=header[0];
                emit(tail[0]);
            }
        }
    }
}
```

```sh
gilt runtime split.gilt --verify --out split
./split/program 1 1
./split/program 0 7
```

The first run prints `A` and the second prints `B`. For either input,
the guard keeps both ranges nonempty and inside the selected array.
The verifier checks that the header and tail do not overlap. The
executable still checks the ranges at runtime.

### Limit byte buffer storage

Use the Cargo compiler with the C backend for a buffer whose length comes
from an argument.

```sh
cat > packet.gilt <<'EOF'
program {
    budget(8);
    buffer packet[arg(1),8] {
        let next = move(packet);
        if arg(1) { print(next[0]); }
    } else { print("refused"); }
}
EOF
gilt runtime packet.gilt --backend c --out packet
./packet/program 4
./packet/program 9
```

The first run prints `0`. The buffer has four zeroed bytes and capacity
for eight. The move transfers those bytes to `next` without allocating.
Reading `packet[0]` after the move is a compile error. Reading `next[4]`
would exit with status 2. The second run
prints `refused` because nine bytes exceed the capacity. The same branch
handles a capacity above the remaining budget or an allocator failure.
Leaving the success block releases its storage, including on `return;`.
Dynamic buffers do not support `--verify`. With the Cargo compiler on
Linux x86-64, you can also build the fixed split example with `--verify`
and run the growable reader from the repository:

```sh
gilt runtime split.gilt --backend direct --verify --out split-direct
./split-direct/program 0 7
gilt runtime examples/packet_reuse.gilt --backend direct --out reader
./reader/program 1 17 42 91 8 9 0 | od -An -tu1
```

The split prints `B`. The reader selects the first input. Nine padding
bytes exceed its budget, so it retries with one. The result is `42 17 59 0`.
Use C for slices of slices, slice reassignment, `copy` and `truncate`.
Direct builds accept `arg(2)` in slice bounds and conditions. Use C if
the position is computed, as in `arg(i)` or `let n = arg(i);` followed
by `slice header = a[0,n] { emit(header[0]); }`.

To retry a smaller request, run this example:

```sh
cat > grow.gilt <<'EOF'
program {
    budget(5);
    buffer b[2,2] {
        reserve(b,2) {} else {
            assert(refusal() == 2);
            print(len(b));
            append(b,42) { print(b[2]); } else { return; }
        }
        truncate(b,1);
        print(capacity(b));
    } else { return; }
}
EOF
gilt runtime grow.gilt --backend c --out grow
./grow/program
```

The program prints `2`, `42` and `3`. Reserving two more bytes requires
six bytes during the copy: two for the old buffer and four for the new one.
The assertion checks that the budget caused the refusal. In a buffer
failure block, `refusal()` returns `1` for an invalid size or overflow,
`2` for insufficient budget and `3` for allocator failure.
The failed request leaves the length at two. Appending one byte fits the
five-byte budget. Truncation keeps the new capacity of three.

### Reuse a packet after its last read

Run these commands from the repository root with the Cargo compiler:

```sh
gilt runtime examples/packet_reuse.gilt --backend c --out reply
./reply/program 1 17 42 91 8 9 0 | od -An -tu1
./reply/program 0 17 42 91 8 9 0 | od -An -tu1
```

The first run prints `42 17 59 0`. The second prints `8 91 99 0`.
The reader reverses the selected header and appends the sum modulo 256.
Nine padding bytes exceed the budget, so it retries with one zero byte.

Insert `left[0] = 0;` just before `let id = header[1];` in a copy of the
example. The compiler and editor highlight `left`. The message gives
the byte offsets of the borrow and the later read. Move the write just
after the read to end the conflict.

The Cargo compiler rejects `budget` with `--verify` on both backends. The installed
standalone compiler rejects `budget` on both backends. Its runtime accepts
fixed `u64` arrays and has no byte slices or source proofs.

### Keep inventory items in order

Run the list example from the repository with the Cargo compiler:

```sh
gilt runtime examples/inventory-list.gilt --backend c --out inventory
./inventory/program
```

The program prints `500: 0` and `300: 8` in insertion order. Removing
the first item puts `300` at index zero. `list<Item> stock[2]` limits
the list to two items. Each item takes nine bytes. `budget(27)` covers
the first item and the new two-item allocation during growth. With
`budget(26)` the second append takes `else` and the program returns
before printing. Lists require a C build without `--verify`.

To exchange two lists with a native program, run:

```sh
gilt runtime examples/inventory-lists.gilt --backend c --out exchange
python3 - <<'PY'
import struct, subprocess
header = b"GL1:Item{sku:8,count:1}\n"
item = struct.pack("<QB", 500, 7)
data = header + struct.pack("<QQQ", 2, 1, 0) + item
out = subprocess.check_output(["./exchange/program"], input=data)
assert out == header + struct.pack("<QQQ", 2, 0, 1) + item
PY
```

The host sends one item and an empty row. The program writes the rows
in reverse order. `read_lists` checks the field layout, both lengths and
the shared budget before replacing either list. Close stdin after the
frame so the program can check for trailing bytes.

To report inventory in numeric key order, run:

```sh
gilt runtime examples/inventory-map.gilt --backend c --out indexed
./indexed/program
```

`map<Item> stock[2] by sku` puts key 2 before key 10 even though the
program inserts 10 first. After the report, lookup prints `0` for key 10.
Replacement prints the previous count `7` for key 2. Removal prints `8`,
then lookup takes `else` and prints `missing`. Maps use the same byte
budget and C build as lists.

To report inventory in Unicode scalar order, run:

```sh
gilt runtime examples/inventory-labels.gilt --backend c --out labels
./labels/program
```

The map uses `label: string` and `by label`. The report prints six entries.
The second label contains a zero between `e` and `z`. The next two labels
look alike, but `e` followed by a combining accent has count 3 and the
single scalar `é` has count 4. The map preserves both spellings.

### Choose a host for two-source search

| Compiler and host | Supported operations | Limits |
| --- | --- | --- |
| Cargo compiler, native C | Spawn, yield, join, cancel, bounded channels and scoped HTTP GET | Runtime checks only. The default worker is cooperative. HTTP uses a separate host pool. |
| Cargo compiler, direct native | Serial runtime subset | Rejects `scope` as an unsupported statement. |
| Standalone compiler, native C or direct | Serial bootstrap subset | Both reject task scopes with status 2 and identify the unsupported token and its byte range. |
| Cargo web build and `gilt-web`, browser | Query validation, decoding and pure publication decisions | JavaScript schedules replies and requests abort. Neither browser nor Wasm builds run native task scopes. |

Use the Cargo compiler's `gilt lsp` to check a `program` while editing.
For example, add `let again = join(answer);` after the join below.
The editor marks `answer` in the second call with `task handle already joined`.
Reuse `value` instead. A clean editor check does not select a backend.
`gilt runtime child.gilt --verify --out checked` rejects `scope` as outside
the verified numeric subset. These unsupported builds leave no new output
directory.

Run the [native and offline browser checks](https://github.com/razzeee/gilt/tree/main/examples/browser-search)
to exercise cancellation and out-of-order replies.

### Join a scoped child

Use the Cargo compiler with the default native backend:

```sh
cat > child.gilt <<'EOF'
program {
    let n = 40;
    scope {
        spawn answer(x = n) { return x + 2; }
        spawn pending(y = n) { print(y); return y; }
        n = 0;
        let value = join(answer);
        print(value);
        if n == 0 { return; }
    }
}
EOF
gilt runtime child.gilt --out child
./child/program
```

The program prints `42` and then `40`. Each spawn copies its `u64` input
before the parent changes `n`. The single worker runs `answer` at its
join. Before `return;` ends the program, it runs `pending` and discards
its result. Normal scope exit runs pending children in creation order.

Inside a child, `yield;` lets the oldest pending sibling run. A later
join reads that sibling's result without repeating its work. If the
parent or a child fails, the worker cancels pending and suspended children.
Output already written stays visible. The program exits with status 2
and reports the first error on stderr, followed by each child's outcome
in spawn order, starting at task 0.

```sh
cat > failure.gilt <<'EOF'
program {
    scope {
        spawn waiting(x = 1) { print(x); yield; print(9); return x; }
        spawn bad(x = 0) { return 1 / x; }
        spawn pending(x = 3) { print(x); return x; }
    }
}
EOF
gilt runtime failure.gilt --out failure
./failure/program
```

Only `1` reaches stdout. The division by zero stops `waiting` at its
yield and prevents `pending` from starting. The outcomes are `cancelled`,
`failed` and `cancelled`.

The parent can call `cancel(pending);` directly in the scope before
joining that handle. A pending child never starts. Repeated requests
have no effect, and a completed child keeps its result. Scope cleanup
skips cancelled children. Joining a cancelled child raises `task cancelled`.

A child can print, write or assert before returning one `u64`. Put each
spawn and join directly inside the same scope. You cannot store a handle
in a variable or join it twice. Active scopes share a limit of 64 children.
Keep scopes and input readers separate. Task scopes require
runtime checks and do not support `--verify`.

### Pass a buffer to a child

```sh
cat > transfer.gilt <<'EOF'
program {
    budget(2);
    buffer packet[1,2] {
        packet[0] = 40;
        scope {
            spawn reader(x = share(packet)) { return x[0]; }
            let before = join(reader);
            spawn writer(y = move(packet)) {
                y[0] = y[0] + 2;
                return y[0];
            }
            let after = join(writer);
            print(before);
            print(after);
        }
    } else { assert(0); }
}
EOF
gilt runtime transfer.gilt --out transfer
./transfer/program
```

The program prints `40` and `42`. `share` lets children read the same
bytes. It accepts a byte buffer, a `bytes` array or a shared byte slice.
Join or cancel all readers before writing, resizing or moving the owner.
Scope exit also ends sharing. For a selected slice, this rule covers
every possible owner. Finish using exclusive slices before a join or
scope exit that can run a child.

`move` gives the child the byte buffer without copying it. The child
can read and write initialized bytes. The parent needs a new value for
`packet` before using it again, even after joining the writer. Completion,
cancellation and failure release the transferred allocation and restore
its budget.

### Pass a record inside a variant

```sh
cat > payload.gilt <<'EOF'
program {
    record Item { data: buffer, add: shared }
    enum Job { Send(Item), Retry(Item) }
    budget(2);
    buffer packet[1,1] {
        buffer delta[1,1] {
            packet[0] = 40;
            delta[0] = 2;
            let item = Item { add: share(delta), data: move(packet) };
            let job = Send(move(item));
            scope {
                spawn writer(Send(Item { data: x, add: y }) = move(job)) {
                    x[0] = x[0] + y[0];
                    return x[0];
                }
                let result = join(writer);
                print(result);
                print(delta[0]);
            }
        } else { assert(0); }
    } else { assert(0); }
}
EOF
gilt runtime payload.gilt --out payload
./payload/program
```

The child writes `42` to the transferred buffer. The parent prints `42`
and can still read `2` from `delta`. Constructing `item` moves `packet`
and keeps `delta` read-only until the child finishes. Moving `item` into
`job` transfers both obligations. Each move consumes its source.

Declare records and single-payload enum variants at program scope before
constructing a named value. Use `buffer` for a moved byte buffer, `shared`
for a read-only capture, and `u8` or `u64` for a copied number. A field
can also hold a previously declared record or enum. The spawn pattern must
match the actual variant and bind every field once. Field order can differ.
You can still construct a value inline at spawn. Wrapping a slice in a
record or variant never lets you move it.

### Send a byte buffer through a bounded channel

```sh
cat > channel.gilt <<'EOF'
program {
    budget(2);
    buffer a[1,1] {
        buffer b[1,1] {
            buffer out[0,0] {
                a[0] = 17;
                b[0] = 93;
                scope {
                    channel q[1];
                    send first(q, move(a));
                    send second(q, move(b));
                    let waiting = poll(second);
                    assert(waiting == 0);
                    let one = receive(q, out);
                    assert(one == 1);
                    print(out[0]);
                    close(q);
                    let two = receive(q, out);
                    assert(two == 1);
                    print(out[0]);
                    let end = receive(q, out);
                    assert(end == 2);
                }
            } else { assert(0); }
        } else { assert(0); }
    } else { assert(0); }
}
EOF
gilt runtime channel.gilt --out channel
./channel/program
```

The program prints `17` then `93`. The first receive frees a slot and
accepts the oldest waiting send before the parent can close the channel.
`receive` replaces `out` only on success. An empty channel returns `0`
while open and `2` after close. Close rejects waiting and future sends.
You can still receive accepted buffers in send order.

Write channel operations directly in their declaring task scope. Use a
literal capacity of 1 through 64. Each send uses one of the scope's child
slots. The sender owns the moved buffer while it waits. Its
capacity still counts against the program's byte budget.

The worker checks the deadline before each operation. It decides a send
when it first accepts the buffer, closes the channel, cancels the sender
or withdraws the send. Later operations cannot change that decision.
`poll` reads the result without consuming the handle. Use
`let result = join(second, out);` once to collect it.

| Result | Meaning | Effect of join |
| --- | --- | --- |
| `0` | Pending | Joining now withdraws the send and returns `4`. |
| `1` | Accepted | The channel owns the buffer. Join leaves `out` unchanged. |
| `2` | Closed | Join replaces `out` with the rejected buffer. |
| `3` | Cancelled by `cancel(second);` | Join replaces `out` with the cancelled buffer. |
| `4` | The scheduler refused the send or the channel was still full at join. | Join returns the buffer in `out`. |

Use a live byte buffer as `out`. Replacing it releases its previous
storage. Scope exit releases any unclaimed buffers and ends pending sends.

Task traces record the first `close` on each channel, even when no sender
is waiting. The number in `close 0` identifies the first channel created.
Replay reports a mismatch if the program skips that close or closes a
different channel. Record a new trace if an older recording omitted a close.

### Limit cooperative work

Recompile the channel example with a queue that holds one waiting sender:

```sh
gcc -DGILT_TASK_QUEUE=1 -DGILT_TASK_LIMIT=1 channel/program.c -o limited
./limited
```

The program still prints `17` then `93`. The first send has finished by
the time the second starts. The second fills the queue. A receive can
wake it even when the worker cannot admit another child.

The limits apply across active scopes. Set them when compiling the generated C.

| Option | Default | What counts |
| --- | --- | --- |
| `GILT_TASK_LIMIT` | 64 | Pending and running children, including waiting sends |
| `GILT_TASK_DEPTH` | 64 | Nested scopes, starting at 1 |
| `GILT_TASK_QUEUE` | 64 | Children awaiting execution and sends waiting for space |
| `GILT_TASK_BYTES` | Program budget | Buffer capacity moved to live children, waiting sends and unread channel items |
| `GILT_TASK_BATCH` | 64 | Child statements between automatic yields |

Use 1 through 64 for the first three limits. The byte limit can be zero.
Shared inputs and rejected buffers stay under the program budget alone.
An excess spawn or scope exits with status 2 and names the limit. A refused
send reports `4` immediately through `poll`. Join it to recover the buffer.
Receive, cancellation and cleanup need no queue space.

Use a positive batch size. The worker counts statements before `return`.
Before the next batch, the child yields to the oldest pending sibling in
its scope. An explicit `yield;` starts a fresh batch. The sibling can yield
to another pending child. Each caller waits for the sibling it started to
finish, so there is no bound on how soon the caller resumes. The worker
cannot interrupt a statement or a blocking host call.

### Run children on native workers

Recompile the `child.gilt` example with two workers:

```sh
gcc -pthread -DGILT_TASK_WORKERS=2 child/program.c -o children
./children
```

The program prints `40` then `42`. Joining `answer` starts both pending
children. The parent waits for both before it prints the result.

`GILT_TASK_WORKERS` accepts 1 through 64 and defaults to 1. With more
than one worker, joining a pending child or leaving a scope runs the
pending children in that scope as a group. The calling thread counts
toward the limit. Each worker takes the oldest pending child when it
finishes or yields. Output from different children can interleave.
Recording or replaying a trace uses the single-worker schedule.

Workers park sends to a full channel and return to the pool. A receive
can dispatch queued sends on its channel before taking the oldest item.
Waiting sends occupy queue slots without tying up workers. Other children
can run while sends wait. The parent can receive or close a channel even
when the queue is full. If it joins a pending child first, it must wait
for the whole group to finish before it can receive. On failure,
workers stop taking work. Running siblings stop at a yield or return.
The parent waits for all workers before it frees their inputs and reports
the first failure. A blocking host call can delay cleanup.

### Set a deadline for child tasks

```sh
cat > timed.gilt <<'EOF'
program {
    import std.v1.clock;
    let end = clock.deadline_ns(1000000000);
    let later = clock.deadline_ns(2000000000);
    let answer = 0;
    scope(end) {
        scope(later) {
            spawn work(x = 40) { yield; return x + 2; }
            let value = join(work);
            answer = value;
        }
    }
    print(answer);
}
EOF
gilt runtime timed.gilt --out timed
./timed/program
```

The program prints `42` if both scopes finish before the first deadline.
The inner scope cannot extend the outer scope's one-second limit. A nested
scope must supply a deadline or inherit one with `scope { ... }`. Each
scope runs its own children and drains them before returning to its parent.

The worker checks monotonic time at scope entry and exit, loop iterations,
child start and completion, yield and resumption, join and cancellation.
At or past the deadline it exits with status 2 and reports `deadline expired`.
Pending and suspended children in the expired scope report `expired`.
An earlier cancellation or completed result stands. If only the inner
deadline expires, the error cancels unfinished work in the outer scope.
The compiler rejects output in timed scopes, including calls through
helpers. On failure in a timed scope, the runtime settles all child outcomes
before reporting them. It allows 100 ms for diagnostics and buffered output
to finish. If a pipe stays full, the program exits with status 2 and can
lose diagnostics or output still in its buffer.

### Replay a cooperative task schedule

Build a separate test executable from the C file in the `timed` example:

```sh
gcc -DGILT_TASK_TRACE=256 timed/program.c -o timed-trace
GILT_TASK_RECORD=run.trace ./timed-trace
GILT_TASK_REPLAY=run.trace ./timed-trace
```

Use a new recording file and keep stdout and stderr open.
The trace stores clock readings and errors,
effective deadlines, task creation and execution order, yields, wakeups and
terminal outcomes and runtime failure reasons. Task IDs in the trace and
diagnostics start at zero and follow spawn order across scopes. Task
arguments and results stay out of the file.

Recording writes to stdout and saves the success or failure of each
stdout check, write and flush. Replay uses those outcomes and the recorded
clock without writing to stdout. Diagnostics still go to stderr. Supply
the same arguments. The trace omits output bytes, so it cannot detect a
change in the value printed by the same operation. Replay detects a changed
limit or batch size only if it changes a recorded event, such as a send
decision or a yield.

Tracing requires a task scope. With `GILT_TASK_TRACE` defined, the C compiler
rejects `std.v1.store` and `std.v1.tcp` calls and local package imports.
Recording and replay reject programs that read files or documents,
use live `std.v1.http`, call `std.v1.stream`, or use `read_lists`
or `write_lists`, even outside a task scope. The runtime checks for these
operations before it opens a trace or runs any statements.

For scoped GETs, supply a script in both modes. With the cancellation
example above, build and run:

```sh
gcc -DGILT_TASK_TRACE=256 fetch/program.c -pthread -lcurl -o fetch-trace
GILT_TASK_HTTP=0a GILT_TASK_RECORD=get.trace ./fetch-trace OK
GILT_TASK_HTTP=0a GILT_TASK_REPLAY=get.trace ./fetch-trace OK
```

The argument supplies the response body instead of a URL. No network
request runs. `0a` acknowledges release after cancellation. A poll can
advance one event. Join and cleanup advance until acknowledgement.
Use a task ID followed by `s` for success, `t` for timeout, `f` for
transport failure or `l` for a limit. For example, `1s0t1a0a` completes
task 1 first, times out task 0, then acknowledges both. Serial GETs
remain unsupported. Keep payloads separate from the trace.
Replay checks each scheduling decision and reports the first
mismatch by event number, starting at one. Trace errors exit with status 3.
On a timed failure, the runtime saves the trace before printing diagnostics.
Both share the 100 ms limit. A slow recording can leave an incomplete file.
Reaching the 256-event limit marks this trace incomplete. Replay rejects
incomplete files, including files missing the final `complete` line.

### Run a numeric loop without GCC

On Linux x86-64, the Cargo compiler can build a numeric `program` directly.
Pass unsigned decimal arguments on the command line.

```sh
cat > count.gilt <<'EOF'
program {
    let n = arg(1);
    let i = 0;
    while i < n invariant i <= n; decreases n - i; {
        i = i + 1;
    }
    assert(i == n);
    print(i);
}
EOF
gilt runtime count.gilt --backend direct --out ordinary
gilt runtime count.gilt --verify --backend direct --out verified
ordinary/program 7
verified/program 7
```

Both print `7`. Only the second build uses Z3 to prove the loop and
assertion. Both executables exit with status 2 on missing or invalid
arguments, checked arithmetic errors and failed assertions. Numeric
`write` omits the newline. Both `write` and `print` accept text literals.

The direct backend also supports zeroed fixed arrays and byte buffers.
`emit(value)` writes one byte without a newline.

```sh
cat > pair.gilt <<'EOF'
program {
    let a[2];
    a[1] = arg(1);
    bytes b[2];
    b[0] = a[1];
    emit(b[1]);
    emit(b[0]);
}
EOF
gilt runtime pair.gilt --backend direct --out pair
pair/program 255 | od -An -tu1
```

The output shows `0 255`. An index outside the array, a byte assignment
above 255 or an `emit` argument above 255 causes exit status 2. Passing
`256` here fails before the program writes either byte. The error reports
the value and the byte offset where the assignment starts.

### Read a file without GCC

On Linux x86-64, use `lines(2)` to open the path in the second argument.
This program prints the first byte of each nonempty line as a decimal number.

```sh
cat > first.gilt <<'EOF'
program {
    assert(arg_is(1, "first"));
    lines(2) {
        if length {
            write("byte=");
            print(byte(0));
        }
    }
}
EOF
gilt runtime first.gilt --backend direct --out first
printf 'A\n\nB' > input.txt
first/program first input.txt
```

The output is `byte=65` followed by `byte=66`. `length` excludes the LF
and counts bytes, including any CR. The final line can end at EOF.
An unreadable file or an index at or beyond `length` causes exit status 2.
`--verify` rejects file input and `arg_is`. Use the C backend for `find`,
`emit;` and regular expressions.

## Build the imperative compiler with an installed stage

On Linux x86-64, an installed standalone stage can build the imperative
compiler without a C compiler, assembler or linker. Run these commands
from the repository root with the installed stage at `stage`:

```sh
stage/gilt-driver runtime bootstrap/compiler.gilt --backend direct --out imperative
imperative/program bootstrap/compiler.gilt c > compiler.c
cmp bootstrap/compiler.in compiler.c
```

`cmp` exits with status 0 when the new compiler translates its own source
to the exact bytes of the reviewed C seed. This checks one translation.
This build retains runtime checks and skips source proofs.
Try the same program with both backends:

```sh
printf '%s\n' 'program { let a[2]; a[1] = 42; print(a[arg(1)]); }' > lookup.gilt
stage/gilt-driver runtime lookup.gilt --backend c --out lookup-c
stage/gilt-driver runtime lookup.gilt --backend direct --out lookup-direct
lookup-c/program 1
lookup-direct/program 1
```

Both print `42`. Passing `2` instead exits with status 2 because the array
has only two elements. Each output directory contains a `build.json` file.
The artifact records `runtime_checks` as `enabled`. The driver neither runs
the program nor proves its source, so `execution` and `source_proof.status`
are `not-run`.

With Z3 installed, check a repair against a separate reviewed source:

```sh
printf '%s\n' 'program { let x = arg(1); if x < 10 { x = x; assert(x > 0); } print(x); }' > reviewed.gilt
printf '%s\n' 'program { let x = arg(1); if x < 10 { x = x + 1; assert(x > 0); } print(x); }' > repaired.gilt
stage/gilt-driver runtime repaired.gilt --verify --baseline reviewed.gilt --out checked
checked/program 0
```

The program prints `1`. For every valid u64 argument, the guard makes
the addition safe and the assertion holds whenever the branch runs.
The driver pins the guard, declarations, assertions and output expressions.
Only assignment values without `arg` calls may change. The proof does
not require the output to stay the same. Omit `--out checked` to print
the proof report without building. Both backends retain runtime checks,
so `checked/program bad` exits with status 2.

To prove a loop over a fixed array, give it one or more `invariant` clauses
and a `decreases` expression. From the repository root, run:

```sh
stage/gilt-driver runtime examples/array_fill.gilt --verify --out fill
fill/program 0 255
fill/program 256 255
```

The first call prints `0`. The second prints `256` after filling the last
element. The proof covers every valid pair of u64 arguments. It checks
array bounds, the invariants on entry and after each iteration, and a
strict decrease in `count - i`. A reviewed baseline also pins the loop
guard, invariants and measure. Ordinary and verified builds check the
annotations at runtime. The installed stage rejects verification of
unannotated loops, quantified invariants, growing tables, file input
and string arguments.

If verification fails, the driver labels solver arguments as abstract
model values. It does not execute them. For example, a loop that starts
at zero and adds two visits only even values. The invariant `i <= 4`
also allows the solver to start an iteration at three.

The C backend uses `CC` or `gcc`. Both backends use the system `sha256sum`.
The driver accepts the bootstrap language with fixed u64 arrays, `lines`, `arg`,
`arg_is`, `write`, `print` and `emit(value)`. Both direct runtime builds
and pure builds accept more than 64 KiB of token text. Reviewed JSON
snapshots and project contract maps can also exceed 64 KiB. Token and
expression tables grow on demand. The direct runtime also accepts
`let a[];` outside loops for a zeroed table that grows on access.
Set `GILT_TOKEN_BYTES` to a positive byte count to limit pure and runtime
token text on both backends. Comments and whitespace do not count. To exercise
exhaustion during example execution, set `GILT_ARITHMETIC_WORDS` to a
positive word count. For example, this command stops before it can store
the sum and exits with status 2:

```sh
printf '%s\n' 'fn f()->bool ensures 1+2==3; {true} test sum {f()}' > sum.gilt
GILT_ARITHMETIC_WORDS=1 second/gilt-driver samples sum.gilt
```

The GCC route for `runtime` fits 65,535
bytes after removing comments and collapsing whitespace outside strings.

The direct emitter grows instruction and relocation tables on demand.
It writes executables larger than 128 KiB in chunks. Each instruction
and its literal data must fit in one 64 KiB buffer. If a long string
causes `instruction storage exhausted`, split the output across shorter
`write` calls. A failed write stops the build before publication.
Omit `--backend direct` to use GCC.

## Check the final Linux x86-64 executable

```sh
echo 'fn next(x: u8) -> u8 ensures result > 0; { if x == 255 { 1 } else { x + 1 } }' > next.gilt
gilt baseline next.gilt --out next.json
gilt build next.gilt --baseline next.json --backend direct --out next-app \
  --require-translation-validation
gilt validate-translation next.gilt next-app/program
```

The production compiler decodes the ELF file and compares its output and
exit status with the source interpreter for all 256 bytes. It supports a
single function with one `u8` argument, a `u8` or `bool` result, and no
calls or preconditions. The example checks that `255` selects the safe
branch and every smaller byte increments. The checker also covers comparisons,
short-circuit expressions and checked `+`, `-`, `*`, `/` and `%`. A source
arithmetic trap requires empty output and exit status 3. `arithmetic_traps`
counts these inputs on success. Each simulation starts at the entry point with one line
such as `0 255` followed by EOF. It assumes successful reads and full
writes. It does not cover malformed input or multiple records.

For `u64` arguments, check a division with an entry condition:

```sh
echo 'fn ratio(x: u64, d: u64) -> u64 requires d != 0; ensures true; { x / d }' > ratio.gilt
gilt baseline ratio.gilt --out ratio.json
gilt build ratio.gilt --baseline ratio.json --backend direct --out ratio-app \
  --require-translation-validation
gilt validate-translation ratio.gilt ratio-app/program
```

The checker accepts one function with 1 to 16 `u64` arguments and a `u64`
or `bool` result. Use comparisons, `!`, `if`, `&&` and `||`. The body
can also use checked `+`, `-`, `*`, `/` and `%`. Omit calls and arithmetic
in `requires`. The source and decoded computation each have a limit of
256 operations, including literals and argument uses.

The checker asks Z3 separately whether the preconditions admit an input.
An impossible entry condition fails validation. For `ratio`, `0 9 2`
prints `4`, while `0 9 0` exits 4 without output. An arithmetic trap on
an admitted input must exit 3. Standalone validation checks that the
executable preserves such traps. The build also requires a source proof
that no admitted input traps.

The checker matches the fixed decimal input and output routines byte for
byte and checks the branch targets that connect them to the computation.
It trusts these routines for one record such as `0 18446744073709551615 2`
followed by LF and EOF, with successful reads and full writes. It asks Z3
whether any input gives different results or exit statuses in the source
and decoded instructions. A pass trusts Z3's answers and records
`translation_admission: sat` and `certificate_replay: not-run`.
`inputs_checked` counts all input tuples as a decimal string, including
rejected inputs. For `ratio` this is `2^128`. A disagreement reports
multiple arguments as an array in declaration order.
Missing or inconclusive solver results block validation. The `u64` check
has a 10-second limit even if the build allows more time.

### Check a tagged return in a direct executable

```sh
echo 'fn flip(x: Result<u8, u64>) -> Result<u64, u8> { match x { Err(n) => Ok(n), Ok(b) => Err(b) } }' > flip.gilt
gilt baseline flip.gilt --out flip.json
gilt build flip.gilt --baseline flip.json --backend direct --out flip-app \
  --require-translation-validation
gilt validate-translation flip.gilt flip-app/program
```

Use one function without `requires`. Match its only argument, an
`Option<u8>`, `Option<u64>`, `Result<u8, u64>` or `Result<u64, u8>`.
Return `None` or a constructor with an unsigned literal or the arm's
bound payload. For example, `match x { None => None, Some(n) => Some(n) }`
preserves an `Option<u64>`.

Send one decimal line `0 TAG PAYLOAD` followed by EOF. The two unsigned
64-bit words use tag 0 for `None` or `Ok` and 1 for `Some` or `Err`.
`None` requires payload 0. A byte payload must fit in 0 through 255.
The callee reads the tag at `rbp+24` and payload at `rbp+16`, returns
them in `r8` and `rax`, and removes both argument words. Success prints
`TAG PAYLOAD` and a newline and exits 0. Invalid encodings exit 4 with
empty stdout. For `flip`, `0 1 256` prints `0 256`. Both `0 0 256` and
`0 2 0` must fail.

The checker compares the accepted ranges, rejection status and both
return expressions in the final image with the source. Each payload
expression is a constant or the unchanged input. This covers all `2^128`
word pairs without a solver. A failure reports `[tag, payload]` as
`input`. The check trusts the byte-matched decimal routines, successful
reads and full writes. It excludes malformed decimal text and multiple
records. The build still requires a separate source proof.

### Check a transfer decision across direct calls

For a transfer decision that calls a helper, build both entries together:

```sh
cat > policy.gilt <<'EOF'
fn covers(balance: u64, amount: u64) -> bool ensures true; { amount <= balance }
fn transfer(balance: u64, amount: u64, limit: u64) -> bool ensures true; {
    amount > 0 && covers(balance, amount) && amount <= limit
}
EOF
gilt baseline policy.gilt --out policy.json
gilt build policy.gilt --baseline policy.json --backend direct --out policy-app \
  --require-translation-validation
gilt validate-translation policy.gilt policy-app/program
printf '1 18446744073709551615 4294967296 4294967296\n' | policy-app/program
```

Entry 1 prints `1`. The checker follows the entry dispatch and relative calls
in the final ELF. It checks argument order, the returned value, frame restoration
and arithmetic traps. `translation_entries` records the query digest and tuple
count for each entry, including `2^192` tuples for `transfer`. To replay a
disagreement, put `entry` before the arguments in `input`.

Use 2 to 16 functions with 1 to 16 `u64` parameters each and a `bool` or
`u64` result. Put guards in the body and omit `requires` and recursion.
The 256-operation limits apply per entry after expanding calls. All entries
share the 10-second limit. Unresolved targets and unknown instructions
give `unsupported`. A pass establishes agreement with the source. The
`ensures true` clauses impose no additional transfer policy.

### Check a linked LLVM comparison

```sh
echo 'fn small(x: u8) -> bool ensures result == (x < 42); { x < 42 }' > small.gilt
gilt baseline small.gilt --out small.json
gilt build small.gilt --baseline small.json --backend llvm --out small-app \
  --require-translation-validation
gilt validate-translation small.gilt small-app/program
clang -O0 small-app/program.ll -o small-debug
gilt validate-translation small.gilt small-debug
```

The LLVM build uses `-O2`. The last two commands link and check the same
IR at `-O0`. Validation reads only the source and final executable. It
checks one `u8 -> bool` function without calls or preconditions. The body
must compare the argument with a literal. The decoder accepts a 64-bit
`cmp` with a sign-extended byte immediate followed by `setb`, `setae`,
`sete`, `setne`, `setbe` or `seta`. It compares the result with the
interpreter for all 256 inputs.

`llvm-linux-x86_64-u8-v1` accepts two fixed Linux PIE layouts produced
with Clang 21.1.8 and GNU ld 2.47.20260726. The checker follows the ELF
entry to `main`. For entry zero, `entry_linkage` identifies the call
through `%rdi` and `%rax` at `-O0` or the inline comparison of `%r14`
that sets `%sil` at `-O2`. `runner_sha256` pins the bytes through the
last file-backed load segment except the GNU build ID and the decoded
instructions. To audit that digest, concatenate the file ranges
`0..0x328`, `0x33c..start` and `end..0x2034` with exclusive ends.
The decoded range `start..end` is `0x1350..0x135d` for the call and
`0x12a9..0x12b3` for the inline comparison. Other layouts, including different startup code, return
`unsupported`. The artifact digest covers the entire file.

The check trusts Linux startup, the dynamic linker, the fixed decimal
runner and libc `getchar`, `printf`, `ferror`, `fflush` and `exit`.
It assumes successful I/O for one record such as `0 42` followed by LF
and EOF. To replay this input on a trusted build, run
`printf '0 42\n' | small-app/program`. Expect `0` and exit status 0.
Translation validation leaves execution and certificate replay at `not-run`.

### Require validation before publication

With `--require-translation-validation`, the production compiler publishes
the output directory only if every artifact passes. The build JSON keeps
`source_proof` separate and records each artifact's path, digest and
`translation_validation` result even on validation failure. Use
`--translation-timeout-ms N` to limit checking time per artifact. Zero
expires immediately. A `timed-out` check blocks the whole build.

The separate `validate-translation` report identifies the source and executable by digest. Only
`translation_validation: passed` exits successfully. A mismatch reports
`failed`, the function, the expression's byte offsets and the input.
An unknown instruction reports `unsupported`.
Exhausting the step limit reports `incomplete`. This command neither
runs the file nor repeats the source proof. It leaves `build.json` intact.

Read `translation_checker` and `translation_trust` to see which checker ran
and what it assumes. `translation_timeout_ms` is null when no wall-clock
limit applies. For `u64` checks, `translation_solver_path` records the
selected command, `translation_solver_executable` identifies the resolved
file when available and `translation_solver_args` lists the arguments.
Standalone call validation compares function bodies. Use `gilt prove` to
check the callees' postconditions.

### Check a bounded runtime loop

Save this program as `loop.gilt`:

```gilt
program {
    let n = arg(1);
    let a[4];
    let i = 0;
    while i < n {
        a[i] = i + 1;
        i = i + 1;
    }
    assert(i == n);
    print(a[3]);
}
```

```sh
gilt runtime loop.gilt --backend direct --out loop-app
gilt validate-translation loop.gilt loop-app/program
```

On Linux x86-64, a pass compares the final ELF's stdout and exit status
with the source for each single decimal argument `0`, `1`, `2`, `3` and
`4`. The first four inputs print `0` and the last prints `4`. All exit 0.
The checker also rejects a decoded store outside the declared array, even
when stdout matches. It trusts the runtime parser, the bounded interpreter,
the decoder, zeroed array memory and fixed decimal I/O and exit routines.
It checks the routines' digest and assumes full writes. It reads no stdin.

Use one `while` with one indexed assignment, one top-level `assert`, one
zeroed array of up to eight `u64` elements and up to eight scalar locals.
Use `arg(1)`, literals, variables, indexing, `+`, `<`, `==` and decimal
`print`. The limits per input are four iterations, 21 stdout bytes including
newlines, 16 operand stack words and 512 decoded operations. A reachable
limit overrun reports `incomplete`. Unknown instructions or helpers report
`unsupported`. A pass makes no claim about other inputs, loop invariants
or termination beyond these bounds. Source proof, certificate replay and
execution remain `not-run`.

## Link a byte function from C

On Linux x86-64, `--emit object` selects the production compiler's direct
backend. It requires Z3 and accepts one `u8 -> u8` or `bool -> bool`
function with optional `requires` clauses. The body must return the
argument or a literal of the same type.

```sh
echo 'fn echo(x: u8) -> u8 requires x > 0; ensures result == x; { x }' > echo.gilt
gilt baseline echo.gilt --out echo.json
gilt build echo.gilt --baseline echo.json --emit object --out echo-lib
cat > client.c <<'EOF'
#include "program.h"
int main(void) {
    uint8_t result = 17;
    if (gilt_v1_echo(0, &result) != GILT_V1_PRECONDITION_FAILED || result != 17)
        return 1;
    return gilt_v1_echo(255, &result) != GILT_V1_OK || result != 255;
}
EOF
cc -Iecho-lib client.c echo-lib/program.o -o client
./client
```

The relocatable ELF object exports one global function, `gilt_v1_`
followed by the source name. ABI version 1 uses the System V AMD64
calling convention. The generated `program.h` declares an `int32_t`
status, a `uint8_t` input and a `uint8_t *` output. The caller owns the
output byte. Every non-null pointer must point to writable storage.
The function never retains the pointer. Booleans use 0 for false and 1
for true.

- `GILT_V1_INVALID_ARGUMENT` (1) means the output pointer was null or
  the boolean input was outside 0 and 1.
- `GILT_V1_PRECONDITION_FAILED` (2) means a `requires` clause failed.
- `GILT_V1_OK` (0) means the call succeeded and wrote one byte.

Errors leave the output unchanged. The client checks that zero fails and
the next call returns 255. The source proof covers admitted inputs. It
does not validate the object.

Use `--emit staticlib` for one or more functions with the same restrictions.
The compiler writes `program.h` and an indexed archive with one ELF object
per function. Reuse the client above to link only `echo`:

```sh
cp echo.gilt bytes.gilt
echo 'fn answer(x: u8) -> u8 ensures result == 42; { 42 }' >> bytes.gilt
gilt baseline bytes.gilt --out bytes.json
gilt build bytes.gilt --baseline bytes.json --emit staticlib --out bytes-lib
cc -Ibytes-lib client.c -Lbytes-lib -lprogram -o client
./client
nm client | grep gilt_v1_
```

The client exits with status 0. `nm` lists only `gilt_v1_echo`.

Use `--emit sharedlib` for the same functions in a position-independent
Linux x86-64 library. The generated `program.h` also declares
`uint32_t gilt_abi_version(void)`. Check the version before calling an export:

```sh
gilt build bytes.gilt --baseline bytes.json --emit sharedlib --out shared
python3 - <<'PY'
import ctypes as c
lib = c.CDLL("./shared/libprogram.so")
lib.gilt_abi_version.restype = c.c_uint32
assert lib.gilt_abi_version() == 1
echo = lib.gilt_v1_echo
echo.argtypes = [c.c_uint8, c.POINTER(c.c_uint8)]
echo.restype = c.c_int32
out = c.c_uint8(17)
assert echo(0, c.byref(out)) == 2 and out.value == 17
assert echo(255, c.byref(out)) == 0 and out.value == 255
PY
```

This checks the loaded library's version and one successful call after a
failed precondition.

## Return records to C

On Linux x86-64, use the production compiler and GCC. Run this from
the repository root:

```sh
gilt runtime examples/transfer_result.gilt --emit sharedlib --out transfers
cat > client.c <<'EOF'
#include "transfers/program.h"
#include <assert.h>
int main(void) {
    assert(gilt_abi_version() == 2);
    uint64_t input[] = {100, 20, 30, 1}, output[3];
    assert(gilt_v2_transfer(input, 4, output, 3) == GILT_V2_OK);
    assert(output[0] == 70 && output[1] == 50 && output[2] == 1);
}
EOF
gcc client.c -Ltransfers -lprogram -Wl,-rpath,'$ORIGIN/transfers' -o client
./client
```

This checks both balances and acceptance for one transfer. `build.json`
lists the library hash, exported symbols and exact word counts. The
runtime command does not prove the source or test the library. It rejects
`--verify`, `--backend direct`, recursion and functions with contracts.
The `build` command keeps its proof requirement and version 1 ABI.

The caller owns both arrays. Pass a `uint64_t` word per scalar, in
parameter and field declaration order. Use 0 or 1 for booleans. A union
uses a zero-based case number followed by its payload and enough zero
words to fill the largest case. `None` and `Ok` are case 0. The library
retains no pointers and leaves the output unchanged on error.

## Pass tagged values from C

The direct backend supports tagged identity functions in Linux x86-64
objects, static archives and shared libraries. The body must return its
single `Option` or `Result` argument unchanged. Omit `requires`.

ABI version 1 passes `gilt_tagged_v1` by value under System V AMD64.
The struct occupies 16 bytes with 8-byte alignment.

| Byte offset | C field | Valid values |
| --- | --- | --- |
| 0 | `uint8_t tag` | 0 for `None` or `Ok`, 1 for `Some` or `Err` |
| 1 | `uint8_t padding[7]` | All seven bytes must be zero |
| 8 | `uint64_t payload` | Zero for `None`, otherwise the selected payload |

`Ok` selects the first `Result` type and `Err` selects the second.
Use 0 or 1 for `bool`. For 8, 16, 32 and 64-bit integers, sign-extend
signed values and zero-extend unsigned values to 64 bits. For example,
`Result<i8, u8>` accepts `UINT64_MAX` for `Ok(-1)` and 255 for `Err(255)`.
Swapping the tags makes both inputs invalid.
Pass a pointer to a writable, caller-owned struct. The function retains
no pointer. Success returns `GILT_V1_OK` and writes all 16 bytes. A null
pointer or invalid field returns `GILT_V1_INVALID_ARGUMENT` and leaves
the output unchanged.

```sh
echo 'fn maybe(x: Result<i8, u8>) -> Result<i8, u8> { x }' > maybe.gilt
gilt baseline maybe.gilt --out maybe.json
gilt build maybe.gilt --baseline maybe.json --emit object --out maybe-lib
cat > maybe.c <<'EOF'
#include "program.h"
int main(void) {
    gilt_tagged_v1 input = {GILT_V1_OK_TAG, {0}, UINT64_MAX}, out = {0};
    if (gilt_v1_maybe(input, &out) != GILT_V1_OK ||
        out.tag != GILT_V1_OK_TAG || out.payload != UINT64_MAX) return 1;
    input.tag = GILT_V1_ERR;
    return gilt_v1_maybe(input, &out) != GILT_V1_INVALID_ARGUMENT ||
           out.tag != GILT_V1_OK_TAG || out.payload != UINT64_MAX;
}
EOF
cc -Imaybe-lib maybe.c maybe-lib/program.o -o maybe
./maybe
```

Exit status 0 confirms that the call preserved `Ok(-1)` and rejected the
same bits as an unsigned byte without overwriting the first result.

On Linux x86-64, Clang 15 or newer can build the same example as an LLVM
shared library. Reuse the C caller above:

```sh
gilt build maybe.gilt --baseline maybe.json --backend llvm --emit sharedlib --out maybe-llvm
cc -Imaybe-llvm maybe.c maybe-llvm/libprogram.so -o maybe-shared
./maybe-shared
```

The LLVM library also accepts a `match` on the single argument. Each arm
must return a constructor with a bound payload, a literal or no payload.
For example, `match x { Ok(n) => Err(n), Err(b) => Ok(b) }` changes
`Result<i8, u8>` to `Result<u8, i8>` and preserves the payload bits.
Omit `requires` and `decreases`.

## Link a rebuilt compiler's object

On Linux x86-64, the rebuilt driver can emit one System V ABI version 1
function. Use Z3 and a reviewed source file:

```sh
echo 'fn maybe(x: Option<u8>) -> Option<u8> { x }' > reviewed.gilt
cp reviewed.gilt candidate.gilt
second/gilt-driver build candidate.gilt --baseline reviewed.gilt --emit object --out lib
cat > caller.c <<'EOF'
#include "program.h"
int main(void) {
    gilt_tagged_v1 in = {GILT_V1_SOME, {0}, 255}, out = {0};
    if (gilt_v1_maybe(in, &out) != GILT_V1_OK) return 1;
    in.tag = GILT_V1_NONE;
    return gilt_v1_maybe(in, &out) != GILT_V1_INVALID_ARGUMENT ||
           out.tag != GILT_V1_SOME || out.payload != 255;
}
EOF
cc -Ilib caller.c lib/program.o -o caller
./caller
```

Exit status 0 confirms that `Some(255)` survived the invalid `None` call.
The driver proves the source and publishes the object, header and
`build.json` together. The report lists both hashes. It leaves execution
and translation validation at `not-run`.

`--emit object` selects the direct backend. Use an `Option` or `Result`
identity without `requires` and payload types `bool`, `u8` or `u64`.
A scalar function can return its single `bool` or `u8` argument or a
literal of the same type. A `u8` function can require `x > N` for its
argument `x` and a byte literal `N` below 255.

For one or more functions with these signatures, build a static library.
Reuse the reviewed source and caller above:

```sh
second/gilt-driver build candidate.gilt --baseline reviewed.gilt --emit staticlib --out archive
cc -Iarchive caller.c archive/libprogram.a -o static-caller
./static-caller
```

The linker selects one member per referenced function. Exit status 0
confirms that the linked function preserved the caller's output on error.

On Linux x86-64, use `ld` to build a shared library for the same caller:

```sh
second/gilt-driver build candidate.gilt --baseline reviewed.gilt --emit sharedlib --out shared
cc -Ishared caller.c ./shared/libprogram.so -o shared-caller
./shared-caller
```

Check `gilt_abi_version() == 1` in a dynamic loader before calling
`gilt_v1_*`. The source proof covers the reviewed contract. The caller
checks the loaded function on the two inputs above.

For runtime checks alone, build the transfer example with a Linux x86-64
C compiler. Run these commands at the repository root:

```sh
second/gilt-driver runtime examples/transfer_result.gilt --emit sharedlib --out transfers
python3 scripts/check_transfer_native.py transfers/libprogram.so
```

The checker calls `gilt_v2_transfer` on nine inputs. ABI version 2 uses
64-bit word buffers. `program.h` gives the required lengths. Status 1
means invalid arguments and status 2 means a failed check. Both leave the
output unchanged. Use booleans, `u8`, `u64`, records and variants
of 1 to 1024 words. Omit contracts, generics, recursion and `--verify`.

## Call a Linux ARM64 library

With the standalone compiler, select `--target linux-arm64` alone and
use `--emit object` or `--emit sharedlib`. Each function takes a single
`bool`, `u8` or `u64` and returns the argument or a literal of the same
type. Use a separate reviewed source as the baseline. The compiler emits
the library and header without running the client.

The production compiler writes `program.h` and either `program.o` for one
function or `libprogram.so` for one or more functions. Both use AAPCS64
and the status codes above. The same byte and boolean functions work on
ARM64. A `u64 -> u64` function can return its argument or a literal and
optionally require that the argument is greater than zero. Pass a writable
`uint64_t` for its result.

```sh
echo 'fn echo(x: u64) -> u64 requires x > 0; ensures result == x; { x }' > wide.gilt
gilt baseline wide.gilt --out wide.json
gilt build wide.gilt --baseline wide.json --target linux-arm64 --emit object --out obj
gilt build wide.gilt --baseline wide.json --target linux-arm64 --emit sharedlib --out lib
```

Run the following on Linux ARM64 to check that both builds preserve all
64 bits after a rejected call:

```sh
cat > wide.c <<'EOF'
#include "program.h"
int main(void) {
    uint64_t out = 17;
    if (gilt_v1_echo(0, &out) != GILT_V1_PRECONDITION_FAILED || out != 17)
        return 1;
    return gilt_v1_echo(UINT64_MAX, &out) != GILT_V1_OK || out != UINT64_MAX;
}
EOF
cc -Iobj wide.c obj/program.o -o direct
./direct
cc -Ilib wide.c -Llib -lprogram -o shared-client
LD_LIBRARY_PATH=./lib ./shared-client
```

## Select a test

```sh
gilt test --list
gilt test --exact src/main.gilt::seven
```

Use `gilt test --failed` to rerun failures from the last completed
selection. Run `gilt verify` without a path for a full project check.

Run `gilt verify src/main.gilt --modular --json` to check one file against
its project contract and prove calls using the callees' contracts. Omit
`--modular` to inline calls. Both modes also check formatting, lint and
examples.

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
