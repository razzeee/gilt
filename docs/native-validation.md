# Bounded native execution validation

`gilt native-check examples/native.proof --out <new-directory>` emits checked C,
compiles it with GCC `-std=c11 -O1 -pipe -s`, executes the resulting binary, and compares
**every admitted input** against the BigInt interpreter. Source contracts must
first pass exhaustive verification. A single `u16` parameter uses all 65,536
input combinations allowed per function. Larger domains, invalid
source contracts, compiler/runtime errors, timeouts and output mismatches fail.

The C translator handles pure calls, branching and short-circuiting, and uses
checked arithmetic helpers. The native program accepts a function index followed
by its numeric arguments on stdin, and emits one result per line. The runner
reads decimal tokens separated by ASCII whitespace. It accepts a leading
plus sign and allows a minus sign only for signed arguments, including
signed payloads selected by their tag. It rejects malformed tokens, overflow,
missing arguments and unknown function indices with exit status 4. EOF between
records succeeds. The runner checks each argument before calling the function.
It carries `u16` values as zero-extended `uint64_t` values and rejects inputs
above 65535. `Option<u8>` replies contain two decimal words: `0 0` for `None`
or `1` followed by the byte for `Some`. An evaluated out-of-range conversion
or arithmetic operation exits with status 3. Validation
covers admitted inputs; it does not promise contract rejection for other inputs.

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
