# Language semantics: `proof-pure-unsigned-v2`

Use `.gilt` for gilt source files.

In pure scalar signatures and conversions, both compilers accept `byte`
as `u8` and the long names `uint8`, `uint16`, `uint32`, `uint64`, `int8`,
`int16`, `int32` and `int64` for the corresponding `u8` through `u64` and
`i8` through `i64` types. The same aliases apply to supported `Option`
and `Result` payloads. There is no `int` type.
The formatter uses short names unless a record or enum declares that name,
including generic declarations. A type parameter shadows a short name only
inside its declaration. Contract snapshots use the long integer name
when the short spelling would match a layout in the same review. Changing only the
spelling preserves the reviewed type. Use `bool` for Booleans. Names such
as `boolean` and `byte` remain available for functions and parameters.

The language server highlights type annotations
and conversion destinations. Hover shows the source spelling and canonical
type, plus the integer range, floating-point precision or meaning of `string`.
In `fn echo(string: string) -> string { string }`, the first and last
`string` refer to the parameter. Formatting preserves both.

The [packet and temperature examples](../site/src/content/docs/commands.md#choose-type-checking-or-exhaustive-checking)
use `gilt exhaustive` and `gilt prove`. The packet accepts every `u16`
length and returns `None` above 255. The temperature precondition admits
only pairs of `i8` values whose sum lies between -128 and 127 inclusive.

Pure functions accept and return `i8`, `i16`, `i32`, `i64`, `u8`, `u16`,
`u32`, `u64`, `bool`, `f32`, `f64`, `string`, `Option<T>` and `Result<T, E>`. A signed integer
with N bits ranges from `-2^(N-1)` through `2^(N-1) - 1`. For example, `i64` holds
-9223372036854775808 through 9223372036854775807. Production native C builds
support signed integers and unary minus. Use `u16` for
values from 0 through 65535 in interpreted examples, exhaustive checks and
symbolic proofs. Use `u32` for values from 0 through 4294967295 in interpreted
examples and symbolic proofs. Contracts can compute larger sums, but call
arguments must fit their parameters. Production native C, Wasm and
JavaScript builds support all signed and unsigned
widths. JavaScript callers use `Number` through 32 bits and `BigInt` for
64 bits. The module checks the argument type and range and uses `BigInt`
for intermediate arithmetic.

Use `convert<T>(value)` to change integer width or signedness. The interpreter
evaluates `value` once and reports `conversion-range` at the conversion if
the value falls outside `T`. In contracts, the operand uses mathematical
integers and the conversion checks the destination range. Neither type
can be `bool`. An existing generic function named `convert` takes precedence.
The [packet example](../examples/packet_length.gilt) checks the range before
it converts. In a function body, `convert<i16>(-32768)` gives the literal
its signed width. In `convert<i16>(x + 1)` with `x: i8`, the addition
still runs at `i8` width. Write `convert<i16>(x) + 1` to widen first.
Production native C, JavaScript and Wasm builds support
checked conversions among all eight integer types.

Wasm exports use `i32` for integers through 32 bits and `i64` for 64-bit
integers. A JavaScript host must check arity, type and range before calling
an export. Use `Number.isInteger` through 32 bits and require `bigint` for
64 bits. For example, reject `-1` and `4294967296` as external `u32` values.
After coercion the module sees the same bits as `4294967295` and `0`.
Read a `u32` result with `value >>> 0` and a `u64` with
`BigInt.asUintN(64, value)`. Read signed results directly. The module
traps if a narrow argument is outside its declared range.

A bounded checked-C backend supports exhaustive native validation for
finite entry domains. See
`native-validation.md`. Pure functions have no I/O or mutable ownership.
The [native program dialect](../skills/gilt/SKILL.md#native-programs-with-runtime-checks)
supports file I/O and scoped byte slices. `buf[start,count]` evaluates both
expressions once when the slice opens. The count must be positive and the
entire range must fit. The compiler rejects invalid literal ranges. It checks
dynamic ranges at runtime and proves them when you use `--verify`.
Two live slices of the same parent may overlap only if both use `slice shared`.
After the last use you can borrow the same range again. A shared slice blocks
writes through its parent. An exclusive slice also blocks parent reads.
You can derive a slice from another slice. Its range is relative to the
parent and must fit inside it. A shared parent permits only shared slices.

You can reuse the owner when no path from that access uses the slice or
a derived slice again. A store through a slice keeps the borrow through
evaluation of its index and value. The compiler checks each branch separately
and includes later loop iterations, starting with the loop condition.
`return;` ends the program and flushes standard output. A branch that
returns can reuse the owner even if the other branch reads the slice
after the `if`. You cannot return from a parallel `files` block.

Use `slice shared s = if flag { a[0,1] } else { b[1,1] } { emit(s[0]); }`
to select a range. The native C runtime evaluates `flag` once and evaluates
only the selected start and count, once each. If overlap depends on the
choice, the runtime compares the selected range with each conflicting live
slice on the same buffer. Testing the same unchanged scalar or literal
`arg` position narrows the borrow to the selected owner in each branch.
After a possible change to the scalar, protect both owners until the last
use. Inside the block, `s = b[0,1];` replaces the borrow.
After a branch, the compiler checks every range that can reach the next
use. A replacement owner must already be in scope when `s` opens. Finish
using slices derived from `s` before reassigning it. `--verify` supports
selection between slices of fixed byte arrays. It checks bounds on each
reachable arm and separation for conflicting slices of the same owner. Both
native backends keep their range checks. Slice reassignment and dynamic allocation remain
outside the proof. A bounds proof assumes the buffers exist.

The runtime baseline protects the selection condition and both ranges.
For a failed range or separation check in straight-line code or a branch
before the first loop in `program`, the verifier can report numeric inputs
such as `arg(1)=0 arg(2)=1`. Run the ordinary build with `0 1` to replay
that input.

If one arm borrows from a slice and the other borrows from its buffer,
reading the result alone does not keep the earlier slice live on the
buffer arm. Reading the earlier slice again can still cause an overlap.
Runtime range errors show the original buffer and the range. They list
numeric arguments read by the selection and bounds expressions for the
affected slices and their parents. This includes arguments read through
`let` bindings such as `let i=arg(1);` until the binding is reassigned.
An out-of-bounds byte access reports the source byte span, index and
length. For a slice it also names the selected buffer and borrow site.
For example, `program { bytes a[1]; slice shared h=a[0,1] { emit(h[arg(1)]); } }`
with argument `2` reports `index=2 length=1 arg(1)=2`.

Save this program as `reuse.gilt` and run
`gilt runtime reuse.gilt --verify --out reuse` followed by `./reuse/program`.
It prints `AB`. Moving the write of `66` before the header read causes a
borrow error.

```gilt
program {
    bytes b[1];
    b[0] = 65;
    slice shared packet = b[0,1] {
        slice shared header = packet[0,1] {
            emit(header[0]);
            if header[0] == 65 {
                b[0] = 66;
                emit(b[0]);
                return;
            }
            emit(header[0]);
        }
    }
}
```

`emit(65);` writes a single byte, `A`, without a newline. Values above 255
fail the runtime range check. `--verify` requires the value to fit for every
input that reaches the statement. In a line reader, `emit;` still copies the
entire input line.

Run `gilt runtime examples/split_buffer.gilt --verify --out split` and
`./split/program 3`. The [example](../examples/split_buffer.gilt) prints `23`.
The proof checks that the two writes reach adjacent bytes for every split
that passes the guard. Other inputs skip both borrows.

In the Cargo compiler's ordinary native runtime, `budget(limit);` sets one
program-wide byte limit for dynamic buffers. Declare it at program scope
before the first allocation. `buffer b[length,capacity] { ... } else { ... }`
evaluates each size once. The success block owns `b` and can read and write
zero-initialized bytes at indices below `length`. Zero capacity needs no
allocation. Creation takes the `else` branch if length exceeds capacity,
capacity exceeds the remaining budget or the allocator refuses the request.
In the `else` block of `buffer`, `reserve` or `append`, `refusal()` returns
`1` for an invalid size or overflow, `2` for insufficient budget and `3`
for allocator failure. The innermost failure block determines the result.
Handling a refusal writes nothing unless the program requests output.
Block exit and `return;` release the current owner's allocation and restore
its budget. A terminating trap exits the process without unwinding blocks.
Parallel file loops cannot create, move or resize buffers. Dynamic buffers require
an ordinary build without `--verify`.

On Linux x86-64, `--backend direct` supports slices of byte arrays and
buffers, including a choice between two owners. It supports `budget`,
creation by length and capacity, `move`, `len`, `capacity`, `append` and
`reserve`. Use C for slices of slices, slice reassignment, `copy` and
`truncate`. Direct builds require literal argument positions such as
`arg(2)` in slice bounds and conditions. This includes arguments read
through scalar bindings. Use C for computed positions such as `arg(i)`.
The installed standalone compiler lacks these byte buffer
operations and runtime proofs.

`let next = move(b);` transfers the allocation to a new owner without
copying bytes. `b = move(next);` transfers it back. Assigning to an existing
owner releases any storage it still owns. A moved binding needs a new value
on every path that reaches a use. A loop must restore any buffer it owned
on entry before the next iteration. Slices use the initialized length as
their bound. Finish using all slices before moving or replacing their owner.

`len(b)` counts initialized bytes and `capacity(b)` counts allocated bytes.
Finish using slices before any of these operations, even when capacity suffices:

- `reserve(b,n) { ... } else { ... }` makes room for `n` additional bytes
  without changing the length.
- `append(b,value) { ... } else { ... }` adds one byte. As with indexed
  writes, a value above 255 traps. The diagnostic reports the value and
  the zero-based byte offset of the statement in the source.
- `truncate(b,n);` keeps the first `n` bytes and retains capacity. A larger
  `n` has no effect. Each later append writes its byte before the program
  can read it.

Growth allocates exactly the required capacity. The budget must cover both
the old and new allocations during the copy. If the required length overflows,
the budget is too small or allocation fails, the `else` block receives the
same owner with its original bytes, length and capacity.

`buffer other = copy(b) { ... } else { ... }` requests independent storage
with the same length and capacity. Both capacities count against the budget.
If the request fails, the `else` block can still use `b`.

### Choose a compiler for packet storage

The production compiler built with Cargo checks ownership in ordinary and
verified builds. Its C backend supports fixed `bytes`, shared and exclusive
slices, conditional selection, reassignment and dynamic storage. Use
`--verify` for fixed ranges and selection. It rejects slice reassignment
and allocation. On Linux x86-64, both C and direct builds can run the
packet reader below.

The installed standalone compiler accepts `let a[2];` for a fixed array
of `u64` values. Neither its C nor its direct runtime accepts `bytes`,
`slice` or `budget`. Its `runtime` command has no `--verify` option.

Run the [packet reader](../examples/packet_reuse.gilt) from the repository
root with the Cargo compiler:

```sh
gilt runtime examples/packet_reuse.gilt --backend c --out reply
./reply/program 1 17 42 91 8 9 0 | od -An -tu1
```

The reply is `42 17 59 0`. The first argument selects the left header.
After the last read the program moves its owner, appends the checksum
and requests nine padding bytes. The eleven-byte budget cannot cover the
old and new allocations, so the reader retries with one byte of padding.
Change `1` to `0` to select the right header and get `8 91 99 0`.

### Bounded lists of records

Run `gilt runtime examples/inventory-list.gilt --backend c --out inventory`
and `./inventory/program` with the Cargo compiler. The program prints
`500: 0` and `300: 8` in insertion order, then `300` after removing the
first item. Lists require the ordinary C runtime. The installed imperative
compiler, direct backend and `--verify` do not support them.

Inside `program`, declare a record such as `record Item { sku: u64, count: u8 }`.
Runtime list records accept only `u64` and `u8` fields. `list<Item> stock[n]`
owns an initially empty list in its block. It evaluates the item limit `n`
once. `len(stock)` and `capacity(stock)` count items. The shared `budget`
counts bytes, including both allocations during growth. An `Item` takes
nine bytes, so growing from one to two items needs 27 bytes.

Each edit takes a success block and a required `else` block:

- `append(stock, Item { sku: 300, count: 0 })` adds an item at the end.
  Growth requests exactly one more slot when full.
- `replace(stock, i, Item { sku: 300, count: 1 })` replaces one whole item.
  Supply each named field exactly once, in any order.
- `remove(stock, i)` shifts later items left and retains capacity.

An invalid edit index, an out-of-range field, a full list or refused
allocation takes `else` with all items, length and capacity unchanged.
Read `stock[i].sku` only when `i < len(stock)`. An invalid read traps,
including any read of an empty list. Slice offsets and lengths count
items. A conditional or reassigned list slice requires the same named
record type for every possible owner. Finish using the slice before
editing or moving any possible owner. A move
transfers the list and its item limit to a binding of the same record type.
Leaving the block releases the storage still owned there.

### Exchange nested lists with a host

`read_lists(a, b) { ... } else { ... }` reads one binary frame through
EOF on standard input. The arguments fix the outer length and row order.
Supply one or more distinct list owners of the same record type. Each row
has its own item limit. Finish using any live slices before reading.
`write_lists(b, a);` borrows both lists for reading and writes one frame
to standard output. Neither operation transfers pointers to the host.
Use serial code outside task scopes in the ordinary native C runtime.
The direct backend, shared libraries, JavaScript and Wasm modules and
verified builds do not support list exchange.

The GL1 frame for `record Item { sku: u64, count: u8 }` contains:

1. The exact text `GL1:Item{sku:8,count:1}` followed by one LF byte.
   Include the record name and each field name and byte width in
   declaration order, without spaces.
2. The row count followed by all row lengths in items, each a
   little-endian `u64`.
3. Each row in order, with consecutive records in field order. Encode
   `u8` as one byte and `u64` as eight little-endian bytes without padding.

The reader checks the header, row count, item limits and total storage
before allocating. Both old and incoming storage count against `budget`.
On success each row has capacity equal to its new length. Invalid input,
including truncation or trailing bytes, and allocation failure release
all temporary rows before `else`. The original owners keep their data,
capacities and limits. Input already consumed is not restored.

### Maps with integer or string keys

Run `gilt runtime examples/inventory-map.gilt --backend c --out inventory`
and `./inventory/program` with the Cargo compiler. Maps have the same
backend and verification limits as lists.

`map<Item> stock[n] by sku` indexes each record by its `u8` or `u64`
field `sku`. Keys are unique. `stock[i]` selects the item at position
`i` in ascending unsigned numeric order. Use `lookup` to read by key.
Each operation requires a success block and an `else` block.

For text keys, run `gilt runtime examples/inventory-labels.gilt --backend c
--out labels` and `./labels/program`. Declare `label: string` and select
`by label`. Iteration compares Unicode scalars lexicographically, with a
shorter prefix first. No operation normalizes text. The example stores
`"e\u{301}"` and `"é"` separately and orders U+E000 before U+1F600.
Embedded zeroes count in comparisons and survive `write` and `print`.

A string key takes eight bytes per entry. Supply a literal or a string
key field from an entry or a snapshot. Use `\0` for a zero, `\\` for a
backslash and `\u{22}` for a quote. Only the key can have type `string`.
Floating-point keys are invalid.

- `insert(stock, Item { sku: 10, count: 0 })` fails if key 10 exists.
- `lookup(stock, 10) as item` succeeds even when `item.count` is zero.
- `replace(stock, Item { sku: 10, count: 4 }) as old` returns the previous
  record and works at capacity.
- `remove(stock, 10) as old` returns the removed record and keeps the slot
  available for reuse.

The last three operations take `else` for a missing key. The success block
receives a read-only copy that survives further edits to the map. A refused
operation preserves every entry, length and capacity. The item limit, byte
budget, growth costs and slice rules match lists. A move transfers the limit
and requires the same record and key field at the destination.

### Running the inventory

```sh
gilt runtime examples/inventory.gilt --backend c --out stock
./stock/program 5 add 10 0 add 2 7 decrease 2 8 lookup 10 0 remove 2 0
```

Pass the request count, then triples of operation, numeric SKU and unsigned
amount. Use zero for the unused amount in `lookup` and `remove`. `add` accepts
a new SKU with 0 to 255 units. `increase` and `decrease` adjust an existing
count within that range. The map holds three SKUs.

Each line gives the result, retained slot count and all `sku:count` pairs:

```text
added 1 10:0
added 2 2:7 10:0
underflow 2 2:7 10:0
0 2 2:7 10:0
removed 2 10:0
```

The rejected decrease leaves both entries intact. Removal frees a slot for
reuse. These are native C runtime checks. The proof below covers a separate,
smaller policy.

### Proving a two-item inventory policy

```sh
gilt check examples/inventory-adjust.gilt
gilt prove examples/inventory-adjust.gilt --baseline examples/inventory-adjust.contracts.json
```

Each key, 0 or 1, is missing or holds zero, one or two units. `check`
enumerates all 16 inventories and all 256 `u8` keys. The precondition
admits 32 lookups and 64 single-unit adjustments across both directions.
`prove` checks lookup and both fields of the new inventory against the
reviewed rules. A missing key, a decrement at zero or an increment at two
leaves the inventory unchanged. The other key never changes.

This proof covers one operation on an immutable record. It does not cover
runtime map mutation, allocation, larger inventories or generic collections.

### Reviewing runtime programs

To protect a reviewed runtime program, keep an independent copy and run
`gilt runtime candidate.gilt --verify --baseline reviewed.gilt`. Append
`--out app` to build after verification. Both inputs are runtime sources.
Only assignment values without `arg` calls may change. Assignments that
can determine slice selection or bounds must also match the review, including
indirect inputs and writes to arrays used in those expressions. The compiler compares
all other tokens, including assertions, loop guards, invariants, measures,
array indices, declarations and output expressions. A passing proof covers
the assertions on paths that reach them. It does not establish that every
path remains reachable or that arbitrary output is unchanged.

A separate Rust journal demo is
documented in `durable-storage.md`.

## Syntax and types

```text
fn increment(x: u64) -> u64
    requires x < 18446744073709551615;
    ensures result == x + 1;

test zero {
    increment(0) == 1
}
```

The first `ensures` can supply the body of a pure function. Write
`ensures result == expression;` and omit the braces. The expression
cannot refer to `result`. The compiler checks it as an ordinary body,
including execution overflow, and keeps every postcondition. Without the
`requires` above, `increment` would overflow at the largest `u64`.
An explicit body such as `{ 1 + x }` must satisfy the same contract.
Functions with `decreases` require an explicit body.

Bodies contain one expression. `result` names the return value only in
postconditions. Identifiers are ASCII. Reserved keywords and `result` cannot
be declaration names. Line comments start with `//` outside quoted text.

In pure function signatures and conversions, `f32` and `float32` denote IEEE 754 binary32.
`f64` and `float64` denote binary64. The formatter uses the short name
unless a declaration shadows it. A decimal literal
has digits on both sides of the point, an exponent such as `e-3` or `E+5`,
or both. The compiler rounds directly to the declared precision, with ties to even.
A finite literal that rounds to infinity is an error. Integer literals
retain their integer type.

A parameter, return type or typed arithmetic or comparison operand supplies
the precision, including through `if` branches. `1.0 == 1e0` alone lacks a
precision. Each `+`, `-`, `*` and `/` rounds to the nearest value at that
precision with ties to even. Mixing `f32` and `f64` is a type error.
Negation reverses the sign, including on zero.
Arithmetic preserves subnormal values.

Use `convert<T>(value)` to change precision or convert between integers and
floats. Integer inputs round directly to the destination precision, with
ties to even. Widening is exact for finite values. Narrowing rounds to
nearest with ties to even. Both preserve the sign of zero. A finite input
that rounds to infinity fails with `conversion-range`.

Conversion to an integer truncates toward zero before checking the range.
For example, `-128.75` as an `f64` converts to `-128` as an `i8`. NaN,
infinity and truncated values outside the destination range fail with
`conversion-range`. A bare decimal needs a precision, so write
`convert<i8>(convert<f64>(-128.75))`. Symbolic proofs, native C, JavaScript
and Wasm support `f32` and `f64` conversions to `i8` and `u8` in function
bodies. Guard `i8` with `x > -129.0 && x < 128.0` and `u8` with
`x > -1.0 && x < 256.0`. Both guards exclude NaN and infinities.
Other floating-point conversions, including conversions in contracts,
remain unsupported for proof and export.

`1.0 / x` yields positive infinity for positive zero and negative infinity
for negative zero. Zero divided by zero yields NaN. Both signs of zero
compare equal. With a NaN operand, only `!=` is true, even when comparing
a NaN with itself. Use `x.is_finite`, `x.is_infinite` and `x.is_nan` to
classify an `f32` or `f64` in a body, contract or test.

For `f64`, adding `1.0` to `16777216.0` gives `16777217.0`. Adding `1.0`
to `9007199254740992.0` rounds back to `9007199254740992.0`.

Use `gilt samples` for concrete calls. The full input domain exceeds the
exhaustive limit. `gilt prove` checks binary32 and binary64 operations in bodies and
contracts, including each rounding step. A counterexample reports the
input precision and hexadecimal bits. Replay preserves the sign of zero.
For NaNs, only the classification is guaranteed. The [native C runner and
shared library](native-validation.md#floating-point-calls) support both
precisions. Tagged payloads and recursive signatures remain unsupported.

Wasm exports use `f32` and `f64` parameters and results. A JavaScript host
passes a `Number`; Wasm rounds it to the parameter precision on entry.

`gilt build --target web` exports scalar `f32` and `f64` as JavaScript
`Number` values. An `f32` argument must already be representable in
binary32. Use `Math.fround` to round a reading before the call. The module
checks host arithmetic at import. It reports `unsupported binary32 rounding`
if `Math.fround` loses the sign of negative zero or fails the rounding or
subnormal checks.

Each binary32 operation rounds with `Math.fround`, including division.
For two binary32 significands, the normalized quotient has a denominator
below 2²⁴. A distinct binary32 midpoint has denominator 2²⁴, so the gap
exceeds 2⁻⁴⁸, larger than the binary64 rounding error. Subnormal results
have coarser spacing. An exact tie stays exact until the binary32 rounding.

For JSON, use the same `type` and `bits` fields as counterexamples. Write
the number with `DataView.setFloat32` or `setFloat64` in big-endian order
and encode the bytes as `0x` followed by 8 or 16 hexadecimal digits.
For example, `{"type":"f32","bits":"0x80000000"}` is negative zero.
Its `f64` encoding is `0x8000000000000000`. Positive and negative infinity
are `0x7f800000` and `0xff800000` for `f32`, or `0x7ff0000000000000`
and `0xfff0000000000000` for `f64`. A NaN has all exponent bits set and a
nonzero fraction.
Serializing a JavaScript number directly loses the sign of zero and turns
infinities and NaNs into `null`.

In pure function signatures, `string` denotes immutable Unicode text. It
remains an identifier elsewhere. Write literals on one line in UTF-8 between
double quotes. Use `\"`, `\\`, `\n`, `\r`, `\t` and `\0` for a quote,
backslash, line feed, carriage return, tab and zero. `\u{1F600}` denotes 😀.
Use one to six hexadecimal digits for a Unicode scalar through `10FFFF`,
excluding surrogates `D800` through `DFFF`. Equality compares the exact
sequence without normalization. Byte buffers do not convert implicitly.

For a string `s`, `s.scalar_count` counts Unicode scalars and `s.utf8_bytes`
counts UTF-8 bytes. Both return `u64` and include embedded zeroes. For
example, `"😀"` has one scalar and four bytes. `"e\u{301}"` has two scalars
and three bytes, even though it forms one grapheme.

`a + b` joins two strings. `s.slice(start, count)` takes `count` scalars
starting at the zero-based scalar index `start`. Both bounds use `u64`.
For example, `("x😀" + "é").slice(1, 2)` returns `"😀é"`. An empty slice
at `s.scalar_count` succeeds. A start or end past the last boundary or
an overflow in `start + count` fails with `slice-bounds`.

Each join or slice returns independent text. The caller can release its
inputs immediately. Dropping the result releases its storage. For each input,
the preconditions, body, postconditions and nested calls share a 1 MiB budget
for UTF-8 bytes produced by joins and slices. The interpreter checks the size
before allocating each result. Exceeding the budget reports `execution-limit`
and leaves exhaustive verification inconclusive.

Use `gilt samples` for string inputs. Exhaustive checking reports an
incomplete result because their domain is unbounded, even with a
precondition. `gilt prove` checks scalar counts, UTF-8 byte lengths and
slice bounds. Each scalar contributes one to four bytes. Slices of the
same input agree on the byte offset at each scalar boundary. A join must
fit in `u64` bytes. These checks do not guarantee that the host can allocate
the result or that evaluation stays within its budget. If the input strings
for a counterexample exceed 1 MiB in total, replay remains inconclusive.
Use examples for string equality and inequality. The [native C shared
library](native-validation.md#owned-utf-8-results) accepts borrowed UTF-8
and returns owned strings. Tagged payloads and recursive signatures do
not support strings.

`gilt build --target web` accepts and returns JavaScript strings. A lone
surrogate raises `TypeError`. Zeroes and combining marks survive unchanged.
Pass `u64` slice arguments as `BigInt`. The second argument to `s.slice`
is a scalar count. The browser `string part = slice;` binding takes an
exclusive scalar end index instead. Each exported call has a 1 MiB budget
for the UTF-8 bytes of concatenation and slice results. Nested calls share
the budget. An operation that would exceed it throws `RangeError` before
constructing its result.

Wasm modules with strings export `memory` and `gilt_release`. Write only
to the first 1 MiB of memory. Pass each string as two unsigned `i32` values:
the offset within that input area and the UTF-8 byte length. Check external
numbers before converting them to `i32`. The module checks the entire range
and UTF-8 encoding, even for unused arguments. An empty input can start at
offset 1048576.

A string result is an owned `[offset, byte_length]` pair outside the input
area. Reuse the input area immediately. Read the result before calling
`gilt_release(offset)` exactly once, even for an empty result. To pass a
result back, copy its bytes into the input area. Each instance holds up to
eight live results of at most 1 MiB each. Joins and slices share a separate
1 MiB budget per exported call. Invalid ranges, malformed UTF-8, invalid
slices and exhaustion trap without modifying live results.

Expressions include decimal integer literals, booleans, variables, parentheses,
`!`, `+`, `-`, `*`, `/`, `%`, comparisons, equality, `&&`, `||`, function calls,
and `if condition { expression } else { expression }`.

Precedence from lowest to highest: `||`, `&&`, equality, ordering, addition and
subtraction, multiplication/division/remainder, unary `!` and `-`, then calls.
Binary operators are left-associative. The compiler checks a directly negated
decimal literal as one value, so `-128` fits `i8`. Negating an expression
whose value is -128 overflows `i8` if the operation executes.

Both branches are type checked; only the selected branch executes. `&&` and `||`
short-circuit. Unsuffixed integer literals acquire their width from an enclosing
return type, call parameter, or other operand. Executable unary minus requires
a signed context. Other unconstrained numeric expressions default to `u8`.
Executable arithmetic cannot mix concrete widths or signedness. Booleans
do not convert to integers.

Calls between functions form an acyclic graph with at most 64 edges on a
path. This includes calls in contracts.

### Named records

Declare records before functions and tests. Fields can hold scalars, records,
enums, `Option` or `Result`. Two declarations define distinct types even when
their fields match.

```gilt
record Item { sku: u64, count: u8 }

fn restock(item: Item) -> Item {
    Item { count: item.count + 1, ..item }
}

test one_more {
    restock(Item { count: 5, sku: 300 }).count == 6
}
```

Supply each field once, in any order. A final `..item` copies the remaining
fields from a value of the same type. The original value stays unchanged.
Select a field with `item.count`. For records of the same type, `==` compares
every field by name and `!=` negates that comparison.

Run `gilt samples examples/inventory_item.gilt` with the production compiler
or `stage/gilt-driver samples examples/inventory_item.gilt` with a standalone
stage. Both run the `inventory` example.
It checks both field orders, the new count, the preserved SKU and the original
count. It makes no claim about other inputs. Project `check` and `test`, `fmt`
and single-file editor navigation and rename support these records.

With the production compiler, run `gilt prove examples/inventory_item.gilt` to see why `restock` needs
a precondition. A count of 255 makes the increment overflow. Add
`requires item.count < 255;` to both functions. In `restock`, add
`ensures result.count == item.count + 1 && result.sku == item.sku;`
after the precondition. Run `gilt prove` again to check the increment and the unchanged
SKU for every admitted item. Exhaustive checks multiply field counts and
add case counts before filtering inputs. This example exceeds the 65,536
input limit because the SKU is a `u64`. The standalone compiler supports
`fmt`, `samples`, project `check`, project `test` and inline proofs for
records with integer, Boolean and nested record fields. ABI v1 excludes
records. The [native runtime ABI](#native-runtime-abi) accepts
records. Browser records use their own syntax.

### Direct tail calls

A function with scalar parameters and result can call itself as the entire
expression in one branch of its outer `if`. Put `decreases` after the
contracts and name an unsigned integer parameter. The Rust compiler accepts
`u8`, `u16`, `u32` and `u64` for `gilt test` and `gilt prove`. Signed
integers can carry values between calls but cannot be the measure.

```text
fn down(n: u32) -> u32
    ensures result == 0;
    decreases n;
{
    if n == 0 { 0 } else { down(n - 1) }
}

test two_steps { down(2) == 0 }
```

`gilt prove` checks the base case and proves that each step supplies safe
arguments, satisfies `requires` and strictly reduces the named parameter.
Only then can the step use the postcondition for the smaller input. Both
proof modes use the recursive contract at call sites. A precondition that
depends on a recursive call leaves the proof incomplete.

Arguments use the old parameter values. The [swap example](../examples/tail.gilt)
relies on this rule. Compiled calls run as loops. The interpreter replays
argument updates to check intermediate postconditions within its evaluation
budget. Mutual recursion and other self calls are unsupported.

### Tagged unions

`Option<T>` has cases `None` and `Some(value)`. `Result<T, E>` has cases
`Ok(value)` and `Err(error)`. Native ABI v1 requires scalar
payloads. A function return, argument or record field supplies the constructor's type,
including inside `if` branches and `match` arms.

Use `match x { None => 0, Some(n) => n }` to inspect an `Option<u8>`.
The input runs once. Each case must occur once, in either order. Each
payload needs a fresh name visible only in its arm. Both arms must have
compatible types. Only the selected arm runs. Use `match` to compare scalar
unions. See [examples and target conventions](union-types.md).

Declare named enums before functions and tests. Each case is empty or
carries one value. The expected argument or return type
selects the enum. Two enums with identical declarations are distinct types.

```gilt
enum InventoryError { Missing, Underflow(u8), Overflow(u8) }

fn code(error: InventoryError) -> u8 {
    match error { Missing => 0, Underflow(n) => 1, Overflow(n) => 2 }
}

test distinct { code(Underflow(7)) != code(Overflow(7)) }
```

Match every case exactly once. Only the selected arm runs. The production
interpreter supports examples and exhaustive checks. Run
`gilt test examples/inventory-error.gilt` to check all 513 inputs per
function and run the two examples. Use `gilt prove` for contracts over
matched payloads, including nested records. Native ABI v1 and workspace
imports do not support named enums.

Run `stage/gilt-driver samples examples/inventory-error.gilt` with the
standalone compiler. The two examples distinguish cases with equal payloads
and check that division in an unselected arm never runs. This command
does not enumerate inputs. Use the production compiler for exhaustive
checks over named enums. For a standalone inline proof with Z3, run
`stage/gilt-driver prove examples/inventory-adjust.gilt --baseline
examples/inventory-adjust.contracts.json --json`. The six solver checks
cover admission and safety for each of the three functions. For a
counterexample, the interpreter replays the input. Read the failing
`expression` and the `counterexample` in the diagnostic. Record fields
and enum payloads appear together, as in `Found(Item{count:7})`.

### Nested values

The production interpreter accepts forward references between declarations.
Layouts must be finite. A cycle through `Option` or `Result` still counts as
a cycle. The compiler reports the declarations involved and limits type
nesting to 128 levels.

```gilt
record Item { count: u8 }
enum Failure { Missing, Full(Item) }
record Reply { outcome: Option<Result<Item, Failure>> }

fn wrap(x: Result<Item, Failure>) -> Reply {
    Reply { outcome: Some(x) }
}

test full {
    wrap(Err(Full(Item { count: 4 }))).outcome == Some(Err(Full(Item { count: 4 })))
}
```

Save this as `reply.gilt` and run `gilt samples reply.gilt`. The test checks
that wrapping the error preserves its case and the item's count. For named
enums and nested unions, `==` requires the same type, case and equal payloads.
The left operand supplies the type for a constructor on the right. Ordering
and arithmetic require individual numeric fields or payloads.

### Web runtime ABI

Run `gilt runtime reply.gilt --emit module --out modules` with the production
compiler. The [web value ABI](../site/src/content/docs/commands.md#web-value-abi)
uses `gilt-js-v2` and `gilt-wasm-v1` in `build.json`. For the example above,
JavaScript `wrap([1, [1, {count: 4}]])` returns
`{outcome: [1, [1, [1, {count: 4}]]]}`. Wasm `wrap(1, 0, 1, 4)` returns
`[1, 1, 0, 1, 4]`. The zero fills the unused `Ok` payload. Both modules
check arguments and arithmetic at runtime. This mode rejects contracts
and recursion and provides no source proof.

### Native runtime ABI

On Linux x86-64, run `gilt runtime reply.gilt --emit sharedlib --out lib`
with the production compiler and GCC. Check `gilt_abi_version() == 2`.
The generated `program.h` declares `gilt_v2_NAME` for each function:

```c
int32_t gilt_v2_wrap(const uint64_t *input, size_t input_words,
                     uint64_t *output, size_t output_words);
```

Pass caller-owned, aligned arrays of native `uint64_t` words. The input
must be readable and the output writable for the entire call. They can
overlap. The library retains no pointers. Use the exact word counts in
`GILT_V2_INPUT_WORDS_NAME` and `GILT_V2_OUTPUT_WORDS_NAME`. Only an empty
argument list permits a null input.

- A scalar occupies one word. `bool` accepts 0 or 1, `u8` accepts 0 through
  255 and `u64` accepts every bit pattern.
- Concatenate parameters and record fields in declaration order.
- A union starts with a one-word tag. Number cases from zero in declaration
  order. `None` and `Ok` use 0. `Some` and `Err` use 1. Follow the tag with
  the selected payload, then zero words up to the largest payload size.
  Apply these rules recursively.

`GILT_V2_OK` (0) means the library wrote a complete result.
`GILT_V2_INVALID_ARGUMENT` (1) covers null pointers, incorrect lengths,
invalid tags, nonzero padding and out-of-range fields.
`GILT_V2_CHECK_FAILED` (2) covers arithmetic errors and invalid results.
Both failures leave the output unchanged.

Each value must occupy 1 to 1024 words. This mode rejects recursion and
functions with `requires` or `ensures`. It checks calls at runtime. It
does not run examples, prove contracts or validate the translation.

To check the native transfer example, run these commands from the repository root:

```sh
gilt runtime examples/transfer_result.gilt --emit sharedlib --out lib
python3 scripts/check_transfer_native.py lib/libprogram.so
```

The checker matches the library bytes against `lib/build.json` and calls
`gilt_v2_transfer` on a copy of those bytes. It compares all three output
words with nine worked examples. For example, if the transfer omits the
credit, input `[100, 20, 30, 1]` returns `[70, 20, 1]` instead of
`[70, 50, 1]`. The last word means authorization on input and acceptance
on output. Exit status 0 means all samples passed, 1 means a call failed
or disagreed, and 2 means the checker could not run the samples.

Use a trusted build directory. Python loads native code and trusts the
build report for compiler and source identity. Compare the JSON digests
with the reviewed inputs and final library before relying on the result.
These samples establish no proof of translation or behavior on other inputs.
Only the production C backend supports this ABI. The standalone compiler
and direct backend cannot emit this shared library.

## Explicit type arguments

Declare type parameters after the name of a record, enum or function.
Supply every argument in order at each type use, record construction and
function call. The expected enum type still determines the case.

```gilt
record Item { count: u8 }
record Entry<T> { key: u8, value: T }
enum Lookup<T> { Found(T), Missing }
fn lookup<T>(entry: Entry<T>, key: u8) -> Lookup<T> {
    if entry.key == key { Found(entry.value) } else { Missing }
}
test zero {
    lookup<Item>(Entry<Item> { key: 1, value: Item { count: 0 } }, 1) == Found(Item { count: 0 })
}
```

Run `gilt samples examples/inventory-lookup.gilt` to check hits and misses
for two item types. `Entry<Item>` and `Entry<Part>` are distinct even when
the records have identical fields. A generic body can pass `entry.value`
to `Found`. It cannot read `entry.value.count` because `T` promises no
fields. Comparing two `T` values directly also fails because a caller could
pass `Option<u8>`, which requires `match`. The compiler checks the declaration
even if no caller uses it.

Repeated uses of the same declaration with the same type arguments share
one specialization per parse. `GILT_SPECIALIZATION_LIMIT` accepts 1 through
256. It limits concrete instances and declaration checks separately. The
combined limit remains 256. When a new instance would exceed either limit,
the diagnostic shows the expansion chain at the use that requested it.
`GILT_PROFILE` reports `parse.specializations` for concrete records, enums
and functions, summed across parses.

Use generics in `gilt samples`. Symbolic proofs, exports and the standalone
compiler do not support generic functions.

## Execution and specification arithmetic

Executable integers use checked arithmetic at **every intermediate
operation**. Literals must fit the inferred width, even in unreachable branches.
Overflow, underflow, division by zero, and remainder by zero are errors. There is
no wrapping arithmetic. A later subtraction cannot make an earlier overflowing
addition valid.

Contract numbers are arbitrary-precision signed integers. Parameters and returned
values are lifted into that mathematical domain. For example, two `u64` balances
may sum to more than `u64::MAX` in a conservation specification. This does not
permit executable arithmetic to overflow.

Division truncates toward zero. A nonzero remainder has the dividend's sign.
For example, `-7 / 3` yields `-2` and `-7 % 3` yields `-1`. In an `i8`
body, `-128 / -1` overflows, but `-128 % -1` yields zero. In a contract,
`-128 / -1` yields `128`.

Calls inside specifications execute the callee's checked body and enforce its
parameter ranges and contracts. Specification arithmetic in call arguments is
unbounded, but the resulting argument must fit the callee's declared type.

Multiple preconditions are an ordered, short-circuiting conjunction. Later
clauses need not be defined if an earlier clause is false. All evaluated
preconditions must be well-defined for every input in the declared type domain.
For admitted inputs, the body must execute safely and every postcondition must
hold. Missing preconditions admit all inputs. Missing postconditions establish
only runtime safety; `lint` flags this omission. A contract admitting no inputs
is rejected as vacuous.

Tests are named boolean expressions. `true` passes; `false` or an execution error
fails. Calls check parameter ranges, preconditions, execution, and postconditions.
Tests are statically checked even when not executed.

## Two verification engines

### Exhaustive (`check`, `test`)

The enumerator visits the complete Cartesian product of each function's input
types. Signed integers start at their minimum and increase by one.
`i8` and `u8` each have 256 values, `i16` and `u16` each have 65,536,
`i32` and `u32` each have 4,294,967,296
and `bool` has two. A union
adds the sizes of its cases, counting `None` once. Zero-argument functions have one
assignment. More than 65,536 combinations, including any `i64` or `u64` parameter, is
inconclusive and makes the command fail. The limit applies before filtering by
preconditions. There is no sampling.

`total_inputs` is the domain size (`usize::MAX` when it cannot be represented).
`admitted_inputs` is the number examined that meet the precondition; it is a
complete count only if enumeration finishes. `check` does not execute tests;
`test` does. An empty file has no exhaustive obligations and is accepted.

### Symbolic (`prove`)

The translator emits integer and boolean SMT-LIB with exact unsigned bounds and
path-sensitive safety predicates. It inlines acyclic calls, including concrete
callee contracts, rather than trusting unproved function specifications.

For each function it asks two questions:

1. Is there a well-defined admitted input? The answer must be **sat**.
2. Is there an input with an undefined evaluated precondition, or an admitted input
   where execution or a postcondition fails? The answer must be **unsat**.

Only this pair accepts the function. `sat` for the second query retrieves an input
model and replays it through the interpreter. A replay disagreement is an
inconclusive tool failure. `unknown`, process errors, malformed output, missing
solvers, and resource limits never establish a proof. `prove` also runs all tests
and requires at least one function.

Each test or counterexample replay has a budget of 100,000 expression
evaluations. Nested calls share the budget. The interpreter skips untaken
branches and short-circuited operands. Exhaustion leaves the check
inconclusive. Preview never saves an exhausted run as a counterexample.

The implementation currently limits symbolic expansion to 50,000 expression
nodes per function, requests a five-second solver timeout per query, and imposes
a ten-second process deadline. Solver output is capped at 4 MiB. These limits can
reject valid programs. They are not proofs of verifier resource bounds.

The exhaustive and symbolic implementations are compared on a generated small-
domain arithmetic corpus and targeted boundary/call/short-circuit regressions.
They share parsing and typing, so this cross-check does not independently verify
those components. Z3's `unsat` answer remains trusted; no separate proof kernel
checks an unsatisfiability certificate yet.

`Verifier` sessions can reuse exact SMT answers obtained earlier in that process.
Default mode inlines nonrecursive calls.
The optional `--modular` mode verifies callees independently and uses their
contracts at call sites; see `modular-verification.md` for acceptance rules.
Tests and static/baseline checks always rerun. See `verified-changes.md` for cache
scope, counters, and measured results.

## Contract baselines

`gilt baseline source.gilt --out new.json` first symbolically verifies the file
and runs its tests, then writes a canonical snapshot. Existing files are never
overwritten. The snapshot includes the semantics version, every function's name,
ordered parameter names/types, result type, and ordered pre/postconditions.
By default, the snapshot excludes implementation bodies, comments, whitespace
and test bodies.

Both compilers follow named types in each signature through nested
fields, case payloads and concrete type arguments. It records field order
and assigns each case its declaration index as a tag. For example:

```sh
gilt baseline examples/transfer_result.gilt --out transfer-review.json
gilt prove examples/transfer_result.gilt --baseline transfer-review.json
```

Swapping the `sender` and `recipient` declarations in `TransferResult`
fails this review even when the named constructors still set both balances
correctly. Project `verify --allow-compatible` also requires the same
layouts. Generic functions remain outside symbolic verification.

Older snapshots can use `u16` or `u32` for both an integer and a named type.
For example, two `u16` parameters and a `u16` record layout do not say which
parameter takes the record. gilt reports `review-required` for either
interpretation. Check the original reviewed source before approving a new
snapshot. Unambiguous snapshots still work.

`gilt prove source.gilt --baseline trusted.json` compares the snapshot before
invoking the solver. Added/removed functions, renamed parameters, changed types,
and any canonical contract change fail. The comparison is intentionally syntactic:
even a logically equivalent contract rewrite needs an explicit baseline update.
Implementation refactors do not require review under the default policy.

With the Rust compiler, `gilt baseline source.gilt --pin-dependencies --out
reviewed.json` writes a version 2 snapshot. It also records the canonical
bodies of functions called by `requires` or `ensures`, including every
helper they call. Names resolve in the reviewed file. The snapshot pins
parameter names and types, return types and contracts as in version 1.
These dependencies must be acyclic, even for calls with `decreases`.
`prove --baseline` applies the policy in the snapshot.

**Trust the baseline's origin, not its filename.** A real CI gate must obtain the
baseline and gate implementation from protected storage or a trusted base revision.
Passing a baseline from the same agent-editable working tree does not prevent that
agent from changing both files. The checked-in CI workflow exercises the feature;
it does not configure repository permissions or establish protected provenance.

### Match a Boolean obligation

The Rust compiler can export the exact inline SMT-LIB queries for one
function without running Z3. For example, save this as `flag.gilt`:

```text
fn flag(x: bool) -> bool requires x; ensures result; { x }
```

Save this independently reviewed contract as `review.json`:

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
gilt obligation flag.gilt --function flag --baseline review.json --out flag.json
gilt obligation flag.gilt --function flag --baseline review.json --check flag.json --json
```

Version 1 requires Boolean parameters, return type and subexpressions
throughout the selected body and contracts. It supports Boolean operators
and conditionals. Calls, arithmetic and tagged values are unsupported.
The baseline must cover the whole file.

`--check` rebuilds both queries using the current parser, type checker,
baseline comparison and SMT translator. Those components remain trusted.
It compares every bundle field, including the semantics, proof mode and
SHA-256 hashes of the source, reviewed baseline and producer executable.
Use the same compiler binary. Even whitespace changes to either input
invalidate the match. The JSON report identifies the exact bundle bytes.

`matched` means the queries agree. The admission query asks whether an
input satisfies the preconditions. The violation query asks whether a
precondition can fail to evaluate safely or an admitted input can violate
the contract. Neither command answers those questions, checks a certificate,
runs examples or validates generated code. Use `gilt prove` for Z3 verification.

### Replay a Boolean proof offline

Use the same `flag.gilt`, `review.json` and Rust compiler executable:

```sh
gilt obligation flag.gilt --function flag --baseline review.json --generate flag.cert
gilt obligation flag.gilt --function flag --baseline review.json --replay flag.cert --json
```

Generation enumerates all Boolean inputs with the source interpreter.
It refuses to publish a certificate if no input is admitted or an admitted
input violates the contract. `generated` means the file was written.
Only `replayed` with `certificate_replay: "passed"` records successful
checking. Neither command starts Z3. The separate Z3 `proof` field stays
`not_run`. Neither command checks executable behavior or gates a build.

The `boolean-split-v1` JSON object has four required fields:

* `format` is `"boolean-split-v1"`.
* `obligation` is the complete version 1 bundle described above. Replay
  compares every field against the reconstructed bundle before checking
  any inference.
* `witness` lists one Boolean per parameter in declaration order. Replay
  evaluates the source preconditions on that input with the interpreter.
* `steps` is a list of bit strings. A prefix rules out violations for all
  extensions of that assignment. Bits follow parameter order, with `0`
  for false and `1` for true.

Read the steps in order with an empty stack. A full assignment is a leaf.
The checker evaluates the reconstructed violation query under that
assignment. It interprets Boolean definitions, `and`, `or`, `not`, `=>`,
`=` and `ite`. The conjunction of the domain and violation assertions
must be false. Push the assignment. For a shorter prefix `s`, pop `s1`
then `s0` and push `s`. Both cases must have been ruled out. The final
stack must contain only `""`, the contradiction with no input assumptions.
For `flag`, the witness is `[true]` and the steps are `["0","1",""]`.
With no parameters, the only proof is `[""]`.

Replay trusts the reviewed inputs, parser, type checker, baseline comparison,
inline SMT translation, source admission interpreter and split checker.
The checker evaluates the query independently of the generator's source
execution. An incorrect source translation can still change what it proves.
Both commands limit certificates to 4,194,304 bytes and functions to 12
parameters. The violation query size in bytes times the number of assignments
must be at most 8,388,608. A malformed, incomplete or unused proof, a failed
check or a limit violation gives a nonzero exit and JSON status `failed`.

### Require replay before publishing a build

```sh
gilt build flag.gilt --baseline review.json --target web --out app --require-replay flag.cert
```

The Rust compiler requires exactly one call-free Boolean function in scalar
gilt source. It runs the usual Z3 verification and checks the certificate
again even when the proof cache answers both queries. The checker runs
`gilt obligation --replay` in a separate process. It defaults to the current
executable. To select a trusted copy, set `GILT_REPLAY_CHECKER` to its
absolute path. Its bytes must match the compiler. `--replay-timeout-ms`
accepts 0 through 60000 and defaults to 10000. Zero expires immediately.
The certificate limits above still apply.

Read `source_proof.status` and `certificate_replay` separately in stdout
and `build.json`. `replay` records the checker, limits, trust assumptions
and input hashes. Each artifact has its own digest, execution status and
translation verdict. Replay covers the source obligation only. If either
required check fails, the command publishes no output directory. An
existing destination is always an error.

## CLI and artifacts

```sh
gilt prove file.gilt --baseline trusted.json --emit new-evidence-directory --json
gilt baseline file.gilt --out new-baseline.json --json
gilt check file.gilt --json
gilt test file.gilt --json
gilt lint file.gilt --json
gilt fmt file.gilt --check
gilt bench file.gilt --json
gilt lsp
gilt chunk base.gilt candidate.gilt --baseline trusted.json --out new-chunk.json --json
gilt merge base.gilt a.json b.json --baseline trusted.json --out merged.gilt --json
gilt bench-workflow benchmarks/changes.gilt.json --rounds 5 --out new-results.json
```

Set `GILT_Z3` to the solver executable, or put `z3` on `PATH`. The setup pins Z3
4.15.4, and reports record the actual solver identity. A source-bound proof report
includes semantics version, SHA-256 hashes of source/baseline/queries, per-function
outcomes, counterexamples, test results, and trusted components. `--emit` requires
a new directory and saves the exact inputs and report. Hashes bind observations to
inputs; they are neither signatures nor independent proof certificates.

Chunk/merge commands additionally require an exact base and supplied baseline,
re-establish the candidate proofs, and publish only a passing combined program.
See `verified-changes.md` for their format and conflict semantics. Benchmark outputs
are empirical observations, not proof certificates or measurements of agent success.

JSON uses `schema_version: 1`; exhaustive and symbolic report shapes are distinct.
Diagnostic spans are zero-based UTF-8 byte offsets with exclusive ends. Numeric
counterexample inputs are JSON numbers up to `u64::MAX`; clients must preserve
64-bit integers rather than round through JavaScript `Number`. Internal values
outside that range serialize as decimal strings.

Exit codes: 0 for success, 1 for unsuccessful checks (including inconclusive
verification and lint findings), 2 for usage/transport/filesystem errors. The latter
are currently stderr text even with `--json`.

`fmt` canonicalizes comment-free files, and refuses to discard comments.
`--check` never rewrites. Formatting does not require successful verification.

`lint` currently uses exhaustive verification before reporting missing
postconditions or literal `ensures true`. These advisory findings produce a
nonzero lint exit. `bench` currently verifies exhaustively, runs tests, warms up
ten times, then times 1,000 test-workload iterations. It includes interpreter,
dynamic contract, and harness overhead; it is not a native performance benchmark
or statistical regression system. These commands remain small-domain tools.

The stdio LSP supports full-document synchronization and formatting. It publishes
syntax and type diagnostics for each open or edited source version, ignores stale
versions and clears diagnostics on close. Type checking uses direct imports in
`modules.json`, including unsaved signatures. A saved or open `gilt.json` takes
precedence. Edition 1 sources remain independent.
In `.gilt` files, definitions, references and hover follow
functions, parameters and match payloads. Hover shows the function signature
or the type of the binding. Each match arm has its own payload scope.
Hover over an integer type to see its source spelling, canonical name and
range. For example, `uint8` shows `uint8: u8 (0 through 255)`.
`textDocument/semanticTokens/full` marks scalar types in pure declarations.
An identifier such as a parameter named `byte` keeps its own binding.
The server uses the first UTF-8, UTF-16 or UTF-32 position encoding the client
offers. It defaults to UTF-16. With `--features editor`, document symbols,
definitions, references and hover can survive an incomplete declaration. Navigation
requires the recovered declarations to type check. Rename requires the full
document to parse and type check. Use `textDocument/prepareRename` to select
a parameter or match payload. `textDocument/rename` returns versioned
`documentChanges` for local bindings and workspace functions. Workspace
function rename requires every affected file to be open and a client that
supports transactional text edits. Standalone function rename returns
unversioned `changes`. The server rejects names that capture another binding
and protects contracts and trusted examples in both saved and unsaved versions
of `gilt.json`. Review the contract baseline separately after a parameter rename.

Request symbolic verification with `gilt/verify`, for example with params
`{"textDocument":{"uri":"file:///example.gilt","version":2},"proofMode":"inline"}`.
The version must match the open document. The server proves that document's
functions in the background while navigation remains available. Only `proved`
establishes a proof. Send `$/cancelRequest` with the request ID to stop it.
A newer verification request replaces the active one. Changes to the document
or its inputs invalidate the proof. The server reserves stdout for protocol messages.
