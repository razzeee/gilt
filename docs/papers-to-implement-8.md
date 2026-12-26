# Papers to implement in gilt, part 8

The [results](paper-priorities.md#implementation-results) cover the first
solver comparison, shared scanner cursor and proof memory measurements.
Allocation profiling across edits and the repair experiment remain open.
The first sentence
of each entry describes the paper. The second gives a test for gilt. Scores
rate fit for gilt today. A 5 uses existing workloads, a 3 needs a prototype,
and a 1 depends on a substantial language or backend change.

## Shortlist

1. **Find the largest compiler allocations, paper 1.** Profile a cold lexer
   build and a sequence of body edits. Try selective caching from paper 2
   only if the same expensive work recurs. Track retained bytes after each edit.
2. **Compare solvers, paper 16.** Save both queries for each function in the
   [bootstrap tests](../tests/bootstrap.rs). Replay the same bytes with both
   solvers before changing the encoding. Check small domains exhaustively.
3. **Shrink repair messages, paper 38.** Replay saved edits against the
   [preview tests](../tests/preview.rs). Require exact reconstruction and
   rejection of stale edits before comparing token counts.
4. **Test borrowing before adding syntax, paper 28.** Model a scanner cursor
   and two views of one buffer. Write the accepted and rejected traces first.

For compiler changes, compare a clean build with each edited build, including
diagnostic locations. Record wall time and peak resident memory for gilt and
its children separately. Keep the [verification rules](language.md#two-verification-engines)
fixed. Count unsupported queries, timeouts and unknown answers separately.
None proves a claim. Use an independent interpreter for executable comparisons.

## Compiler memory, incremental compilation and self-hosting

1. [Taking a Closer Look: An Outlier-Driven Approach to Compilation-Time Optimization](https://doi.org/10.4230/LIPIcs.ECOOP.2024.20) (5/5).
   Per-function profiles exposed GraalVM regressions that whole-program totals hid.
   Rank gilt functions by bytes allocated during translation and test whether streaming the largest query lowers peak memory without changing its bytes.

2. [Selective Memoization](https://www.cs.cmu.edu/~rwh/papers/memoization/popl.pdf) (5/5).
   The programmer chooses which dependencies determine equality for reuse.
   Cache inferred expression widths without source offsets and shift a function down one line. Require a cache hit with the new error location and a miss when a parameter changes width.

3. [Adaptive Functional Programming](https://www.cs.cmu.edu/~rwh/papers/afp/popl02.pdf) (4/5).
   Change propagation updates a graph of data and control dependencies as the program runs.
   Redirect a contract call from one helper to another and edit the old helper. Check that the caller stops rebuilding and still matches a clean check.

4. [Adaptive Memoization](https://www.cs.cmu.edu/~rwh/papers/admem/long.pdf) (3/5).
   A nearby cached computation can supply a starting point if the system repairs its changed dependencies.
   Patch a cached expression tree after a literal edit and count node visits against reparsing. Reject reuse if a width error disappears.

5. [Adapton: Composable, Demand-Driven Incremental Computation](https://doi.org/10.1145/2594291.2594324) (4/5).
   Adapton delays repair until a consumer demands the result.
   Edit two independent functions and request diagnostics for one. Check that only one rebuilds immediately and a subsequent full check catches a fault in the other.

6. [Incremental Computation with Names](https://doi.org/10.1145/2814270.2814305) (5/5).
   Explicit names let a program identify corresponding computations across runs.
   Key parsed declarations by module and name plus content validation. Prepend a helper and compare reuse with ordinal keys, then replace a body under the same name.

7. [Fungi: Typed incremental computation with names](https://arxiv.org/abs/1808.07826) (3/5).
   Local constraints on names establish global uniqueness in well-typed programs.
   Give generated obligations separate namespaces for admission and safety. Generate repeated helper names across modules and reject any collision before cache lookup.

8. [Two for the Price of One: A Model for Parallel and Incremental Computation](https://www.microsoft.com/en-us/research/publication/two-for-the-price-of-one-a-model-for-parallel-and-incremental-computation/) (3/5).
   A recorded parallel dependency graph lets later runs repeat only affected work.
   Schedule independent type checks on two workers after a shared helper changes. Compare elapsed time, memory and diagnostic order with serial recomputation.

9. [A Separate Compilation Extension to Standard ML](https://www.cs.cmu.edu/~rwh/papers/smlsc/mlw.pdf) (4/5).
   Named units group declarations and make imports explicit.
   Type-check a caller against a saved signature after a body edit. Require fewer parsed bytes and verify that a failing callee still blocks the full proof.

10. [A Minimalistic Verified Bootstrapped Compiler (Proof Pearl)](https://www.cse.chalmers.se/~myreen/cpp2021-bootstrap-myreen.pdf) (4/5).
    Myreen's self-hosting compiler treats x86-64 as a stack machine with the top value in a register.
    Write a bounded postfix emitter in gilt and count the input constructs it cannot yet compile in its own source. Compare every supported expression with the interpreter.

11. [The Verified CakeML Compiler Backend](https://cakeml.org/jfp19.pdf) (3/5).
    CakeML removes language constructs in stages with separate semantics for each intermediate language.
    Lower one gilt function at a time after collecting signatures. Require lower peak memory on many independent functions and identical output for forward calls.

12. [Do You Have Space for Dessert? A Verified Space Cost Semantics for CakeML Programs](https://cakeml.org/oopsla20.pdf) (4/5).
    CakeML relates space costs at an intermediate language to generated machine code.
    Predict maximum live scanner temporaries from expression nesting and instrument the generated C. Treat any observed excess as a counterexample to the bound.

13. [Mimalloc: Free List Sharding in Action](https://www.microsoft.com/en-us/research/publication/mimalloc-free-list-sharding-in-action/) (4/5).
    Mimalloc uses three page-local free lists to separate allocation and deallocation paths.
    Compare the same gilt binary under the system allocator and mimalloc across repeated previews. Check whether peak memory falls without increasing cold build time.

14. [Packrat Parsing: Simple, Powerful, Lazy, Linear Time](https://bford.info/pub/lang/packrat-icfp02.pdf) (3/5).
    Packrat parsing bounds backtracking time through memoization at a space cost tied to input length.
    Compare whole-file and per-function memo tables on long sequences of shallow declarations. Require equal parse trees and a peak table size independent of declaration count in the second version.

15. [Parsing Expression Grammars: A Recognition-Based Syntactic Foundation](https://bford.info/pub/lang/peg.pdf) (3/5).
    Prioritized choice resolves alternatives by order and permits lexical rules in the grammar.
    Try a scannerless parser for the bootstrap subset. Measure token storage saved and reject any change in how it reads `ifx`, `<=` or a trailing comment.

## Verification time, proof reuse and solver alternatives

16. [cvc5: A Versatile and Industrial-Strength SMT Solver](https://theory.stanford.edu/~barrett/pubs/BBB+22.pdf) (5/5).
    The authors compare cvc5 with CVC4 and Z3 across SMT-LIB benchmarks.
    Replay gilt's integer and Boolean queries in cvc5 and Z3 under equal limits. Compare solved counts and median time, and replay every reported failure in gilt.

17. [A Comprehensive Study of k-Portfolios of Recent SAT Solvers](https://doi.org/10.4230/LIPIcs.SAT.2022.2) (4/5).
    The study measures how portfolio size affects the benefit of complementary solvers.
    Choose a Z3 fallback cutoff on lexer queries and freeze it for ledger queries. Require more decisive answers than either solver alone under the same total time budget.

18. [Migrating Solver State](https://doi.org/10.4230/LIPIcs.SAT.2022.27) (3/5).
    A subset of SAT solver state can carry useful search progress across process boundaries.
    Compare restoring a saved clause database with starting a fresh SAT worker on the same Boolean obligation. Include serialization time and reject a snapshot after any formula change.

19. [Introducing Intel(R) SAT Solver](https://doi.org/10.4230/LIPIcs.SAT.2022.8) (3/5).
    Incremental lazy backtracking retains assignments between queries until they require revision.
    Encode Boolean admission checks under assumptions and compare IntelSAT with fresh runs. Alternate contradictory assumptions to expose leaked assignments.

20. [Murxla: A Modular and Highly Extensible API Fuzzer for SMT Solvers](https://theory.stanford.edu/~barrett/pubs/NPB22.pdf) (4/5).
    Murxla generates solver API call sequences that formula-only tests miss.
    Generate legal push, pop and model requests around saved gilt queries. Require the persistent worker to match isolated runs after every pop and forced restart.

21. [Syntax-Guided Rewrite Rule Enumeration for SMT Solvers](https://theory.stanford.edu/~barrett/pubs/NRB+19.pdf) (5/5).
    Enumeration finds simplifications absent from a solver's existing rules.
    Enumerate small repeated bounds in gilt queries and prove each replacement equivalent before timing it. Reject any rule that hides overflow in `(x + 1) - 1`.

22. [Flexible Proof Production in an Industrial-Strength SMT Solver](https://theory.stanford.edu/~barrett/pubs/BRK+22.pdf) (4/5).
    The proof architecture supports detailed evidence for complex solver operations.
    Request cvc5 proofs for unsatisfiable lexer safety queries. Measure generation overhead and count how many an independent checker accepts without trusted gaps.

23. [Lazy Proofs for DPLL(T)-Based SMT Solvers](https://theory.stanford.edu/~barrett/pubs/KBT+16.pdf) (3/5).
    The solver builds Boolean and theory proofs separately and combines them on demand.
    Compare eager certificate assembly with assembly only for retained preview candidates. Require lower peak memory and independently check every retained certificate.

24. [SMTCoq: A Plug-In for Integrating SMT Solvers into Coq](https://theory.stanford.edu/~barrett/pubs/EMT+17.pdf) (3/5).
    A verified checker validates external certificates for supported fragments.
    Replay certificates for Boolean-only obligations against the exact current formula. Compare replay time with solving again and require rejection after negating the goal.

25. [DRAT-based Bit-Vector Proofs in CVC4](https://theory.stanford.edu/~barrett/pubs/ONP+19.pdf) (2/5).
    The authors compare three ways to integrate SAT proofs after bit-vector translation.
    For a `u8` addition prototype, check both the translation and the SAT certificate. Compare with exhaustive execution and require detection of a missing carry check.

26. [IPASIR-UP: User Propagators for CDCL](https://doi.org/10.4230/LIPIcs.SAT.2023.8) (2/5).
    Callbacks let domain code inspect and influence a SAT solver's search.
    Propagate byte bounds on demand in a SAT prototype and compare clause count and time with eager encoding. Check every answer against byte enumeration.

27. [InferType: A Compiler Toolkit for Implementing Efficient Constraint-Based Type Inference](https://doi.org/10.4230/LIPIcs.ECOOP.2024.23) (3/5).
    InferType computes type structure before sending nested constraints to Z3.
    Propagate known unsigned ranges before emitting safety queries. Count omitted bounds and require agreement with exhaustive checks on unreachable branches and underflow.

## Ownership, borrowing and allocation

28. [Oxide: The Essence of Rust](https://arxiv.org/abs/1903.00982) (5/5).
    Oxide models lifetimes as approximations of where references can originate.
    Track both possible buffer owners after a conditional view selection. Reject writes to either possible owner while the view remains live and accept writes after its last use.

29. [A Type System for Borrowing Permissions](https://www.cs.cmu.edu/~aldrich/papers/borrowing-popl11.pdf) (4/5).
    The type system lends unique access to a field without clearing and restoring the field at runtime.
    Borrow a scanner's byte buffer for a helper call. Require zero field writes, restored access on return and rejection of an escaping view.

30. [Ownership Domains: Separating Aliasing Policy from Mechanism](https://www.cs.cmu.edu/~aldrich/papers/ecoop04.pdf) (3/5).
    Each object can have several domains with explicit rules for aliases between them.
    Separate browser input and durable state into domains. Permit copying an identifier but reject storing a view into a request that ends before the state does.

31. [Permission-Based Ownership: Encapsulating State in Higher-Order Typed Languages](https://www.cs.cmu.edu/~aldrich/papers/pldi05.pdf) (3/5).
    Ownership permissions protect mutable representation even in a language with first-class functions.
    Give only ledger operations permission to mutate a backing array. Accept two read handles and reject mutation through either handle, including through a helper.

32. [Linear Haskell: practical linearity in a higher-order polymorphic language](https://arxiv.org/abs/1710.09756) (4/5).
    Linearity belongs to the function arrow, so the same data type supports different use rules.
    Mark a buffer parameter as consumed and check uses per branch. Accept one use in each alternative and reject two uses on one path.

33. [Resource Polymorphism](https://arxiv.org/abs/1803.02796) (2/5).
    The proposal combines destructors, moves and borrowing in an ML-style language.
    Model a host buffer with a counted destructor. Move it through a conditional and require exactly one release on success and on a checked arithmetic error.

34. [Counting Immutable Beans: Reference Counting Optimized for Purely Functional Programming](https://arxiv.org/abs/1908.05647) (4/5).
    Inferred borrowing reduces reference count updates for arguments a function only inspects.
    Infer borrows for read-only search helpers. Count reference updates per search and check that returning a retained input still extends its lifetime.

35. [Perceus: Garbage Free Reference Counting with Reuse](https://www.microsoft.com/en-us/research/publication/perceus-garbage-free-reference-counting-with-reuse-2/) (4/5).
    Precise reference counts expose opportunities to reuse storage at the last use.
    Update a ledger record with and without a live snapshot. Require fewer allocations in the unique case and unchanged snapshot contents in the shared case.

36. [Reference Counting with Frame Limited Reuse](https://www.microsoft.com/en-us/research/publication/reference-counting-with-frame-limited-reuse/) (4/5).
    Saving objects for later reuse can increase peak heap use without bound, so the authors guide reuse by drops.
    Compare frame-local reuse with an unrestricted pool across increasingly deep helper chains. Check whether retained bytes stop growing after each return.

37. [FP²: Fully in-Place Functional Programming](https://www.microsoft.com/en-us/research/publication/fp2-fully-in-place-functional-programming-2/) (4/5).
    The linear calculus guarantees constant stack space and no allocation or deallocation for qualifying functions on unshared inputs.
    Try prefix reversal on uniquely owned buffers of increasing lengths. Require zero heap operations inside reversal and compare every result with a copying implementation.

## Language design for agents, token use and repair

38. [Efficient Training of Language Models to Fill in the Middle](https://arxiv.org/abs/2207.14255) (5/5).
    Moving a middle span after its surrounding context teaches infilling.
    Encode recorded gilt repairs as one replacement span plus a source digest. Compare tokens with whole-function replies under a fixed tokenizer and reject stale digests.

39. [PICARD: Parsing Incrementally for Constrained Auto-Regressive Decoding from Language Models](https://arxiv.org/abs/2109.05093) (4/5).
    PICARD rejects tokens that cannot continue a valid SQL parse.
    Replay valid gilt files one tokenizer piece at a time. Require no false rejections across split identifiers and earlier rejection than end of file for an extra closing brace.

40. [Agentless: Demystifying LLM-based Software Engineering Agents](https://arxiv.org/abs/2407.01489) (5/5).
    Agentless separates fault localization, repair and patch validation.
    Rank editable functions by distance from a failed obligation. Compare coverage of recorded fixes with source order at the same context budget.

41. [LLMLingua: Compressing Prompts for Accelerated Inference of Large Language Models](https://arxiv.org/abs/2310.05736) (4/5).
    LLMLingua assigns a budget before it compresses individual tokens.
    Reserve space for the failing clause and input before trimming a gilt report. Compare token counts with the full report and verify every retained input still replays.

42. [Lost in the Middle: How Language Models Use Long Contexts](https://arxiv.org/abs/2307.03172) (3/5).
    Retrieval accuracy varied with evidence position and often fell in the middle.
    Put the first failed clause at the start of preview output. Compare the fraction of complete clause and witness pairs visible under fixed prefix limits with the current order.

43. [CRITIC: Large Language Models Can Self-Correct with Tool-Interactive Critiquing](https://arxiv.org/abs/2305.11738) (4/5).
    CRITIC uses external tool feedback to revise candidate answers.
    Attach the interpreter's first failing operation to each stored witness. Measure whether this separates distinct arithmetic faults that currently yield identical repair messages.

44. [CodeT: Code Generation with Generated Tests](https://arxiv.org/abs/2207.10397) (4/5).
    CodeT uses agreement between generated tests and candidate programs to rank solutions.
    Rank fixed gilt mutants with generated boundary tests and compare the rank of the first independently verified repair with submission order. Include several mutants with the same bug.

45. [LLMLingua-2: Data Distillation for Efficient and Faithful Task-Agnostic Prompt Compression](https://arxiv.org/abs/2403.12968) (3/5).
    The authors formulate extractive compression as token classification.
    Label gilt diagnostic spans by whether replay needs them. Compare extraction with line truncation at equal token counts and check exact preservation of signs, widths and operators.

## Native and browser code generation

46. [Verified Compilation of CakeML to Multiple Machine-Code Targets](https://cakeml.org/cpp17.pdf) (4/5).
    CakeML shares compiler definitions and proofs across targets with different word sizes.
    Lower checked addition once before C and JavaScript emission. Compare each executable with arbitrary-precision arithmetic near the JavaScript safe integer limit and `u64::MAX`.

47. [Verifying Peephole Rewriting in SSA Compiler IRs](https://doi.org/10.4230/LIPIcs.ITP.2024.9) (4/5).
    A generic calculus covers local rewrites even inside nested control-flow regions.
    Test folding `false && e` and `e && false` when `e` divides by zero. Require the first fold to preserve the result and the second to fail validation on both targets.

48. [Correctly Compiling Proofs About Programs Without Proving Compilers Correct](https://doi.org/10.4230/LIPIcs.ITP.2024.33) (3/5).
    A proof compiler can establish selected target properties even for some incorrect compilers.
    Translate a byte-range assertion into a separate check on emitted C. Inject a wrong but in-range return and an out-of-range intermediate to distinguish what the assertion covers.

49. [Concolic Execution for WebAssembly](https://doi.org/10.4230/LIPIcs.ECOOP.2022.11) (3/5).
    WASP explores paths directly in WebAssembly modules.
    Compile the C scanner to WebAssembly and compare branch coverage with a fixed byte corpus at equal input counts. Replay new paths against the interpreter.

50. [Modular Abstract Definitional Interpreters for WebAssembly](https://doi.org/10.4230/LIPIcs.ECOOP.2023.5) (2/5).
    One interpreter supports several analyses by changing how it represents values and effects.
    Run constant propagation on a WebAssembly scanner build. Count removable branches and compare the simplified module with an independent scanner on every byte pair.
