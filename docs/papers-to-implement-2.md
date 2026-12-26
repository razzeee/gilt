# Papers to implement in gilt, part 2

Start with the [bootstrap lexer](profiling.md#bootstrap-checks). We can ask
whether two builds produce identical bytes and whether the executable consumes
the right bytes in a token. A compiler that always stops at the first digit in
`a1` could pass the first check and fail the second.

The experiments and decision criteria below are proposals. An initial local
check for section 2 found identical C, executable, inputs and outputs across
two build directories. It used the same compiler and GCC both times. We have
yet to run the negative control or compare independent compiler generations.

## 1. Check where an identifier ends

[CakeML: A Verified Implementation of ML](https://cakeml.org/popl14.pdf),
Ramana Kumar, Magnus O. Myreen, Michael Norrish and Scott Owens, POPL 2014.

**Published result.** Section 9 describes how the authors translated a function
defined in higher-order logic into CakeML with a proof that the translation
implements the function. They used their verified compiler to compile that
function to bytecode. The function itself contains the compiler, so this step
bootstraps the compiler inside the logic.

**Local gap.** The [native bootstrap test](../tests/bootstrap.rs)
checks 1,024 answers against Rust. The [production lexer](../src/syntax.rs#L112-L130)
also has to choose which predicate to apply at each offset. A digit can extend
an identifier but cannot start one.

**First change.** Before adding buffer access, try a two-byte `identifier_len`
function beside the [byte rules](../bootstrap/lexer.proof#L13-L23). Return zero
if the first byte cannot start an identifier. Otherwise return two if the
second byte can continue it, and one if it cannot. Specify the result with
explicit ASCII ranges so the contract never calls the predicates under test.
Prove the source and compare the native answers with a separate Rust scan.

**Decision test.** Require agreement on all 65,536 pairs. Substitute
`identifier_start` for `identifier_continue` in the body and require a source
failure on a case like `a1`. Make the same substitution only in emitted C and
require a native mismatch. Keep the two failures distinct. This checks one
scanner decision. It leaves end of input, longer tokens and the correctness
of the compiler itself open.

## 2. Compare two builds before comparing compiler generations

[Countering Trusting Trust through Diverse Double-Compiling](https://dwheeler.com/trusting-trust/acsac-countering-trusting-trust-20050922-alt.pdf),
David A. Wheeler, ACSAC 2005.

**Published mechanism.** Sections 4 and 5 cover a compiler that builds itself.
A trusted second compiler builds the compiler source. Its output builds the
same source again. Compare that second result byte for byte with the compiler
under test and its self-rebuild. See [Wheeler's correction to section 4](https://dwheeler.com/trusting-trust/).
The argument requires compatible semantics, controlled build inputs and
deterministic self-compilation. Agreement establishes correspondence with the
source under those assumptions. The source can still contain a bug.

**Local gap.** [Native validation](../src/native.rs#L241-L300) records hashes
and checks that execution leaves the binary unchanged. It never rebuilds it.
The [planned compiler generations](profiling.md#bootstrap-checks) still depend
on language support for the compiler itself.

**First change.** Run `native-check` on `bootstrap/lexer.proof` twice in fresh
directories with different absolute paths. Pin the `gilt` executable, GCC,
linker, target and flags. Record their identities with each run. Compare
`program.c`, `program`, the input corpus and both output files byte for byte.
Keep timing profiles outside the comparison.

**Decision test.** Require both runs to pass and every file to match. Append
one byte to a copy of the binary after validation and require the comparison
to flag it even with identical saved outputs. Report the first differing
artifact before investigating path or timestamp leaks. Call a clean pair
reproducible under those conditions. Both runs share stage zero and GCC.
Diverse double-compiling must wait for a self-hosted compiler and a trusted
second way to build it.

## 3. Check one full-width native comparison

[Alive2: Bounded Translation Validation for LLVM](https://web.ist.utl.pt/nuno.lopes/pubs/alive2-pldi21.pdf),
Nuno P. Lopes, Juneyoung Lee, Chung-Kil Hur, Zhengyang Liu and John Regehr,
PLDI 2021.

**Published result.** Section 1 describes checking whether a target LLVM IR
function refines its source. For deterministic, fully defined functions this
amounts to equivalence. The authors report 47 new bugs from checking LLVM's
unit tests. Bounds such as loop unrolling can hide bugs.

**Local gap.** The [C emitter](../src/native.rs#L76-L111) uses `uint64_t`,
but [native enumeration](../src/native.rs#L205-L225) accepts only `bool` and
`u8` inputs. A signed comparison can agree with every byte test and reverse
the order of zero and `2^63`.

**First change.** Try a separate check for a proved `min(x: u64, y: u64)`
with no precondition. Translate the source body by hand to a reference LLVM
IR function with an unsigned comparison and a `select`. In a test copy of
the emitted C, expose the corresponding static function so Clang retains it.
Compare its optimized IR with the reference using Alive2. Match the parameter
and return types and reject unexpected input restrictions.

**Decision test.** Require refinement for the original and a counterexample
after replacing the target's unsigned comparison with a signed one. Replay
the pair against the interpreter and both IR functions. Treat unsupported
instructions and timeouts as inconclusive. Keep this check separate from
[`native-check`](native-validation.md). The handwritten reference can be
wrong, and the comparison stops before machine code or the GCC executable.

## 4. Check JavaScript when the body and contract share a translation error

[Compiler Validation via Equivalence Modulo Inputs](https://www.cs.ucdavis.edu/~su/publications/emi.pdf),
Vu Le, Mehrdad Afshari and Zhendong Su, PLDI 2014.

**Published result.** The authors profiled C programs on selected inputs and
pruned code those runs never executed. The variants had to agree on those
inputs. The abstract reports 147 confirmed unique GCC and LLVM bug reports
over eleven months. That count covers C compiler testing.

**Local gap.** In [canPublish](../examples/browser-search/policy.vts#L8-L11),
the body repeats the guarantee's Boolean expression. The [JavaScript emitter](../src/web.rs#L158-L175)
translates both through `js`. A mistake in `&&` can make the runtime check
agree with a wrong answer.

**First change.** Reverse the operands in the body to
`current === ticket && active`. Keep the protected contract fixed and prove
both versions. For inactive calls the original skips the comparison while
the variant evaluates it. Both operands are pure and total, so we can also
check active calls. Try equal and unequal tickets drawn from zero, `2^63` and
`2^64 - 1`. Run both modules under Node with `bigint` arguments. Compare
each answer with the interpreter on the lowered source.

**Decision test.** In a test emitter, drop the left operand of `&&` in both
the body and the guarantee. For inactive equal tickets the original now returns
`true` and its runtime check agrees. Require the interpreter comparison to
catch that wrong return. The variant should throw a postcondition error on
the same call. Require both signals and check that the [existing Node cases](../tests/web.rs#L77-L80)
still pass with the faulty emitter on the original.
Both paths share the frontend, and a few tickets cannot cover all `u64` pairs.

## 5. Let an agent check a body edit before saving it

[SWE-agent: Agent-Computer Interfaces Enable Automated Software Engineering](https://arxiv.org/pdf/2405.15793v3),
John Yang, Carlos E. Jimenez, Alexander Wettig, Kilian Lieret, Shunyu Yao,
Karthik Narasimhan and Ofir Press, 2024.

**Published result.** In table 3 the editor with linting resolved 18.0% of
SWE-bench Lite tasks. The editor without linting resolved 15.0%. The paper
studies an editing interface. It gives no estimate for blocking edits on
proof failures.

**Local gap.** The [agent instructions](../skills/gilt/SKILL.md#L14-L26)
describe checks on files. The [workflow benchmark](../src/workflow.rs#L49-L70)
already replaces named function bodies in memory. An agent could use that
operation to inspect a proposed edit while keeping a working file intact.

**First change.** Try a preview command for one `.proof` body. Take the
function name, replacement expression and expected source hash. Reject stale
input. Parse and type-check the whole candidate and compare it with the
trusted baseline. Return the proposed diff and diagnostics with ranges
relative to the candidate. Leave saving and the full proof as separate steps
so an agent can still coordinate changes across functions.

**Decision test.** Give fresh sessions matched single-function repairs and
paired edits that need an intermediate type error. Offer preview to half.
Fix the model, token budget and time limit. Count protected proofs that also
pass hidden tests, time spent fixing invalid edits and stale writes. Keep
preview if it reduces repair time without fewer completed tasks in either
group. Require zero file changes on preview, including stale requests. A
successful preview still leaves the proof open.
