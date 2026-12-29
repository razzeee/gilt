# Bounded native execution validation

`gilt native-check examples/native.proof --out <new-directory>` emits checked C,
compiles it with GCC `-std=c11 -O1 -pipe -s`, executes the resulting binary, and compares
**every admitted input** against the BigInt interpreter. Source contracts must
first pass exhaustive verification. A single `u16` parameter uses all 65,536
input combinations allowed per function. Larger domains, invalid
source contracts, compiler/runtime errors, timeouts and output mismatches fail.

The C translator handles pure calls, branching and short-circuiting, and uses
checked arithmetic helpers. The native program accepts a function index followed
by its numeric arguments on stdin, and emits one result per line. Separate
tokens with ASCII whitespace. For decimal integer tokens it accepts a leading
plus sign and allows a minus sign only for signed arguments, including
signed payloads selected by their tag. It rejects malformed tokens, overflow,
missing arguments and unknown function indices with exit status 4. EOF between
records succeeds. The runner checks each argument before calling the function.
It carries `u16` values as zero-extended `uint64_t` values and rejects inputs
above 65535. `Option<u8>` replies contain two decimal words: `0 0` for `None`
or `1` followed by the byte for `Some`. An evaluated out-of-range conversion
or arithmetic operation exits with status 3. Validation
covers admitted inputs; it does not promise contract rejection for other inputs.

## Floating-point calls

The pure C runner reads and writes one compact JSON object per floating-point
value. Use `{"type":"f32","bits":"0x80000000"}` for negative zero or
`{"type":"f64","bits":"0x7ff0000000000000"}` for positive infinity.
Either field can come first. Use exactly 8 or 16 lowercase hexadecimal
digits, respectively, and no internal whitespace. The runner rejects a
wrong precision or malformed token with status 4. It writes one quiet NaN
encoding per precision. Compare NaNs by classification.

The Linux x86-64 C shared library passes `f32` as `float` and `f64` as
`double`. Use `float *` and `double *` for results. Libraries with floating-point
code require the default SSE controls: round to nearest with ties to even,
masked exceptions and gradual underflow. Other settings return status 1
without writing the result. Both C targets round each operation separately.
`native-check` still rejects full floating-point input domains.

## Scalar C library

On Linux x86-64, use `gilt build adjust.gilt --baseline reviewed.gilt
--backend c --emit sharedlib --out lib` to produce `libprogram.so` and
`program.h`. The `x86_64-linux-sysv-gilt-c-v1` ABI exports `gilt_c_v1_NAME`
for each scalar function. Pass signed values sign-extended to `int64_t`
and unsigned values and Booleans zero-extended to `uint64_t`. Pass a writable
pointer to the corresponding result type last. The function returns `int32_t`
status 0 and writes the result on success. A null pointer or out-of-range
argument returns 1. Arithmetic and conversion failures return 3. Neither
failure writes a result. Callers must satisfy `requires` clauses.

Both interfaces truncate signed division toward zero. At each signed minimum,
division by -1 fails and remainder by -1 returns zero.

### Owned UTF-8 results

The C shared library represents `string` as `gilt_utf8` with `const uint8_t
*data` and `uint64_t len`. The length counts bytes, including embedded zeroes.
There is no terminator. Pass a readable, immutable range of exactly `len`
bytes for the duration of the call. A null pointer is valid only for zero
length. The library rejects lengths above `PTRDIFF_MAX` and malformed UTF-8
with status 1. C cannot check whether a non-null address spans the claimed
range. Slice offsets and counts use Unicode scalars. Invalid slices return 3.

Supply a separate writable output slot. On success the caller owns the
result and can free its input immediately. Keep the library loaded and call
`gilt_utf8_release(&result)` once per successful string result before
reusing the slot. This clears both fields. Copies of the descriptor share
the allocation and become invalid on release. Never release borrowed
inputs or free result bytes directly.

Each call can allocate up to 1 MiB for concatenations, their bookkeeping
and the final copy. Slices borrow bytes internally. Allocation failure or
budget exhaustion returns 2. All failures leave the output unchanged.
The library frees temporary storage on every return. Source proofs cover
lengths and slice bounds. They cannot establish memory availability or
the validity of caller pointers.

Artifacts include C, the actual executable, source, full input corpus, expected
and actual outputs, and a report binding source/C/binary/corpus/output hashes.
Mutation tests deliberately replace a translated identity with a constant and
verify rejection. Arithmetic, calls, branching and short-circuit behavior are
compared independently against the interpreter.

## Exact assurance boundary

This is **exhaustive translation execution validation for a finite domain**, not
an independently checked SMT certificate or a proof of a compiler. It establishes
that the exact tested executable produced the reference outputs for all admitted
inputs in the recorded run on this host. Future execution relies on deterministic
behavior and the same host/runtime assumptions. It does not establish arbitrary
`u64` programs, memory safety of arbitrary C, timing properties, all possible host
states, future recompilations, or native correctness of the durable-store module.

The parser/type checker, BigInt interpreter, enumerator, comparison harness and
host OS/hardware remain trusted. GCC's emitted behavior is checked for the covered
inputs rather than assumed from its source translation; GCC itself is not formally
verified. Source-level SMT verification retains its separate Z3 trust boundary.
