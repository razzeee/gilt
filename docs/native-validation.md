# Bounded native execution validation

`gilt native-check examples/native.proof --out <new-directory>` emits checked C,
compiles it with GCC `-std=c11 -O1 -pipe -s`, executes the resulting binary, and compares
**every admitted input** against the BigInt interpreter. Source contracts must
first pass exhaustive verification. Only `bool`/`u8` entry parameters are supported,
with at most 65,536 input combinations per function. Larger domains, invalid
source contracts, compiler/runtime errors, timeouts and output mismatches fail.

The C translator handles pure calls, branching and short-circuiting, and uses
checked arithmetic helpers. The native program accepts a function index followed
by its numeric arguments on stdin, and emits one result per line. The runner
reads unsigned decimal tokens separated by ASCII whitespace. It accepts a
leading plus sign and rejects negative values, malformed tokens, overflow,
missing arguments and unknown function indices with exit status 4. Validation
covers admitted inputs; it does not promise contract rejection for other inputs.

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
