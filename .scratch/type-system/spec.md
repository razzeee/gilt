# Name and verify integers, floating-point values and strings in gilt

**Status:** ready-for-agent

## Problem Statement

A developer reading a policy needs to know what a value means, which inputs it accepts and which operations can fail. The pure language offers `bool`, `u8` and `u64`. A 16-bit device reading needs a wider type and a separate range contract. A temperature below zero needs an encoding that every caller must understand. Those workarounds make signatures less informative and move checks into application code.

Longer names may make signatures easier to read. They also cost space, and existing programs can use names such as `byte` and `boolean` for functions and parameters. A spelling change must preserve those programs and their reviewed contracts. A change to width or signedness must remain visible to reviewers even when the current examples happen to fit both types.

Application developers also need fractional measurements and user-entered text. Encoding readings as scaled integers forces every caller to agree on a scale. Passing text as raw bytes makes every caller responsible for encoding, length and lifetime. A proof about a rounded reading or a text limit must describe what the application actually computes.

## Solution

Keep `bool` as the only Boolean type name. Accept descriptive integer names in type positions. Keep the existing short names as formatter output while evaluating the integer alternatives. Extend pure functions with unsigned 16-bit and 32-bit integers, then signed integers at 8, 16, 32 and 64 bits. Make conversions explicit and checked. Carry the declared range through examples, proofs, diagnostics and generated applications.

Deliver the first complete example as a packet length that accepts every unsigned 16-bit value and safely converts a bounded length to a byte. Follow it with a signed temperature adjustment that handles negative readings and rejects overflow. For both, a reviewer can check the source contract and independently run the generated program on boundary inputs.

Add `f32` and `f64` for IEEE 754 arithmetic and `string` for immutable Unicode text. Use a labeled sensor reading as the application example. A native program and a browser client accept the same multilingual label, reject an invalid length and decide whether a finite reading crosses a threshold after rounding.

## User Stories

1. As a developer, I want all Boolean signatures to use `bool`, so that I see the same spelling in source, diagnostics and documentation.
2. As a protocol author, I want `uint8` and `byte` to describe the same unsigned range, so that I can use the vocabulary of a protocol.
3. As a maintainer, I want short type names to stay valid, so that existing projects build without a migration.
4. As a library author, I want to keep a function called `byte`, so that adopting a compiler update does not break callers.
5. As a reviewer, I want the formatter to choose one spelling per type, so that spelling preferences do not cause repeated changes.
6. As a tooling author, I want a stable type identity independent of source spelling, so that aliases do not create incompatible interfaces.
7. As a researcher, I want to compare spelling choices on equivalent edits, so that I can distinguish familiarity from a measurable difference in repair success.
8. As a device developer, I want an unsigned 16-bit parameter, so that the signature describes the entire range of a reading.
9. As a protocol author, I want an unsigned 32-bit field, so that a caller cannot supply a value outside the wire format.
10. As a sensor developer, I want signed integers, so that I can represent negative measurements directly.
11. As a financial developer, I want an exact signed 64-bit delta, so that I can represent debits and credits without floating-point rounding.
12. As a developer, I want to write the smallest signed value directly, so that I do not need a special arithmetic expression for it.
13. As a maintainer, I want old unannotated expressions to keep their inferred types, so that introducing new widths cannot change an existing result.
14. As a policy author, I want mixed arithmetic to require a deliberate conversion, so that a negative input cannot silently become a large positive value.
15. As a developer, I want safe widening to be easy to prove, so that I can calculate a sum in a larger range.
16. As a parser author, I want failed narrowing to be observable, so that I can reject an invalid length before using it.
17. As a developer, I want precise rules for negative division and remainder, so that native and browser applications agree.
18. As a reviewer, I want every evaluated intermediate checked, so that a later operation cannot conceal overflow.
19. As a contract author, I want unbounded arithmetic in specifications, so that I can state a conservation law even when a sum exceeds the machine range.
20. As a library author, I want signed and unsigned payloads in `Option` and `Result`, so that I can return an exact reading or a typed error.
21. As a caller, I want a changed provider type to invalidate affected calls, so that a saved proof cannot hide a new range error.
22. As a reviewer, I want an unchanged snapshot to accept equivalent type spellings, so that a spelling edit does not require approving a new contract.
23. As a reviewer, I want a signedness change rejected under that same snapshot, so that a different input domain requires explicit review.
24. As a tester, I want an exhaustive check of a single 16-bit input, so that I can check every value independently of the solver.
25. As a verifier user, I want an explicit incomplete result above the exhaustive limit, so that I know when to request symbolic proof.
26. As a developer, I want an exact counterexample and the original failing expression, so that I can replay a signed boundary failure.
27. As a native integrator, I want documented argument representations and rejection rules, so that foreign callers cannot accidentally truncate inputs.
28. As a web developer, I want exact 64-bit values across JavaScript and Wasm, so that a value survives a browser round trip.
29. As an installed compiler user, I want an accurate list of supported types per operation, so that I know whether a build can run on my host.
30. As an editor user, I want hover and diagnostics to explain the type's range, so that I can repair a mismatch without looking it up.
31. As a release engineer, I want a failed target to leave prior outputs intact, so that clients cannot consume a partial release.
32. As a compiler maintainer, I want to measure the cost of each new width, so that adding a small integer does not make unrelated builds more expensive without explanation.
33. As a sensor developer, I want a single-precision reading, so that I can preserve the device's rounding behavior.
34. As an application developer, I want double-precision calculations, so that I can choose a wider precision when a result depends on it.
35. As a policy author, I want to reject nonfinite readings explicitly, so that a missing reading cannot pass a threshold check.
36. As a reviewer, I want a proof to account for rounding after each operation, so that it covers the actual branch the application takes.
37. As a developer, I want exact floating-point counterexamples, so that I can replay failures involving signed zero and nearby representable values.
38. As a user, I want my name to survive a native and browser round trip, so that neither application loses characters.
39. As a library author, I want to pass and return immutable strings, so that callers can retain results after the original input goes away.
40. As a protocol developer, I want separate byte and Unicode scalar counts, so that I can check both storage limits and input policies.
41. As a developer, I want invalid text and invalid slices to fail predictably, so that a partial result cannot reach a caller.
42. As a reviewer, I want string length guards proved against the declared units, so that a valid multibyte string cannot bypass a limit.
43. As an operator, I want bounded string allocation and explicit cleanup, so that repeated requests do not consume unbounded memory.
44. As an integrator, I want to see which float and string operations support proof on each target, so that I can require the right checks before release.

## Implementation Decisions

### Names and compatibility

- [REQ-spellings] Keep `bool` as the only Boolean type name. Reject `boolean` in type positions and preserve it as an ordinary identifier. For every supported width N, use `uN` and `uintN` for unsigned values and `iN` and `intN` for signed values. Each pair denotes one type. `byte` is also an alias for `u8`. Do not introduce a machine-dependent `int` or an implicit character encoding.
- [REQ-context] Recognize new names only where the grammar expects a type, including tagged payloads and conversion destinations. Preserve existing rules for previously reserved words. Keep previously legal function, test and parameter names, references and match bindings valid after the [migration to `.gilt`](../standalone-release/spec.md). Preserve case sensitivity and original byte ranges.
- [REQ-format] Emit `bool`, `uN` and `iN` consistently in formatted source and stable machine-readable type fields. Formatting must be idempotent and preserve identifiers and comments. Explain canonical spelling when a formatting gate rejects an otherwise valid alias. Never rewrite a trusted input as part of checking it.
- [REQ-naming-study] Prepare a separate, versioned Split comparison of short integer names, descriptive integer names and the `byte` alternative. Use `bool` in every variant. Hold tasks, contracts, accepted semantics and feedback constant. Counterbalance order and record correctness, repairs, tokens and formatting effects separately. Assess human readability separately from model outcomes. Rehearse with fixed examples only. Preserve existing protocols and require explicit approval for new trials and for any change of canonical spelling.

### Numeric behavior

- [REQ-unsigned] Add `u16` and `u32` to pure signatures, literals, calls, conditional expressions, comparisons, tests and contracts. An unsigned N-bit value ranges from zero through 2ᴺ − 1. Retain the existing `u8` and `u64` behavior. Use the same range rules in every context that accepts these scalars.
- [REQ-signed] Add `i8`, `i16`, `i32` and `i64`. An N-bit signed integer ranges from −2⁽ᴺ⁻¹⁾ through 2⁽ᴺ⁻¹⁾ − 1. For example, `i8` spans −128 through 127. Use two's complement at binary interfaces. Compare signed values according to their mathematical order.
- [REQ-literals] Preserve contextual inference from return types, parameters and operands. Keep the existing `u8` default for unconstrained nonnegative executable expressions. Require signed context for an otherwise ambiguous negative executable literal. Parse unary minus above multiplication and below calls. Range-check a directly negated decimal literal as a unit so the minimum value is legal. Reject out-of-range executable literals even on unreachable paths. Keep binary subtraction unchanged.
- [REQ-arithmetic] Check each evaluated arithmetic operation in its declared type. Reject overflow, underflow, negation of the signed minimum and zero divisors. Signed division truncates toward zero. Remainder has the dividend's sign or is zero. Minimum divided by minus one overflows. Minimum remainder minus one is zero and must avoid any host operation that would trap or invoke undefined behavior. Preserve conditional and Boolean short-circuit evaluation.
- [REQ-conversions] Require an explicit checked integer conversion when concrete width or signedness differs. Use a destination type in a dedicated conversion expression, proposed as `convert<T>(value)`. Recognize the form contextually and preserve existing calls and comparisons involving a function named `convert`. Evaluate the operand once. Preserve its mathematical value if representable and fail at the conversion otherwise. Reject Boolean conversions, silent truncation, wrapping and implicit promotions. A caller can guard the conversion and return `None` or an error on failure.
- [REQ-unions] Allow each new scalar as an `Option` or `Result` payload. Resolve constructor literals through the expected payload type. Preserve case identity, match exhaustiveness, payload bounds and the existing restriction to scalar payloads. Validate a payload using the selected case, including mixed signed and unsigned cases of the same width.
- [REQ-recursion] Permit new scalar arguments and results in the supported decreasing tail-call form. Allow unsigned measures at the new widths. Retain simultaneous argument updates, proof of strict decrease and the runtime guard. Reject signed measures until a separate termination rule defines their lower bound.

### Floating point

- [REQ-float-types] Support `f32` and `f64` in pure parameters, results, calls, conditional expressions, examples and contracts. Accept `float32` and `float64` in type positions and format to the short names. Preserve existing identifiers. Require a precision from context for decimal and exponent literals. Round directly to the chosen precision and diagnose a finite literal that overflows. Keep integer-only inference unchanged.
- [REQ-float-operations] Use IEEE 754 binary32 and binary64 with round to nearest, ties to even, after each addition, subtraction, multiplication and division. Preserve subnormals, infinities and signed zeros. Support negation, comparisons and explicit finite, infinity and NaN tests. NaN compares unequal to every value, including itself. Division by zero follows IEEE rules for floats. Forbid implicit precision changes, reassociation, fused contraction and flushing subnormals to zero.
- [REQ-float-conversion] Require explicit conversions between integer and floating-point types and between precisions. Round integer-to-float and precision narrowing to the destination format. Reject a finite conversion that overflows to infinity. Float-to-integer conversion truncates toward zero and rejects nonfinite inputs and out-of-range truncated values before any host cast. Preserve negative zero across floating-point conversions.
- [REQ-float-proof] Prove admission and safety for a single-precision threshold policy with a finite guard and a rounded addition, then cover double precision. Use exact floating-point semantics in both bodies and contracts. A mathematical real approximation cannot establish a floating-point result. Report precision and replayable bit patterns for concrete failures. Distinguish unsupported operations and exhausted solver budgets from proof success. Do not promise NaN payload preservation.
- [REQ-float-targets] Preserve the declared precision through native, JavaScript and Wasm calls and results. A JavaScript host must reproduce binary32 rounding at every required step, including division. Specify exact boundary encodings for negative zero and nonfinite values without emitting invalid JSON. Compare finite results and signed zeros by bits and NaNs by classification. Reject targets that cannot meet the documented behavior.

### Strings

- [REQ-string-type] Add `string` as an immutable sequence of Unicode scalar values in pure signatures, literals, calls, conditional expressions, examples and contracts. Preserve existing identifiers named `string`. Specify quoted literals and escapes for quotes, backslashes, line breaks, tabs, zero and Unicode scalars. Reject invalid escapes, surrogate code points and malformed UTF-8 at their source. Keep byte buffers distinct and require explicit decoding.
- [REQ-string-operations] Support empty strings, embedded zeroes, exact sequence equality, concatenation, scalar count, UTF-8 byte count and checked slicing by scalar start and count. Return counts as `u64`. Permit an empty slice at the end. Reject out-of-range slices and overflowing bounds without clipping. Perform no implicit normalization. Keep grapheme counts and UTF-16 offsets distinct from scalar counts.
- [REQ-string-storage] Define storage ownership, lifetime and release for borrowed arguments and returned text. A result must remain valid after its input is released. Check encoded size and allocation limits before constructing results. Report exhaustion without partial output or memory leaks. Measure repeated concatenation, slicing and release with retained memory and peak allocation reported separately.
- [REQ-string-targets] Define a length-delimited UTF-8 interface with explicit ownership for native and Wasm consumers. Validate lengths and accessible memory before decoding where the host provides bounds. Document native caller obligations. Reject malformed UTF-8 and unpaired JavaScript surrogates without replacement. Share scalar indexing and equality rules with the browser application milestone. That milestone owns JSON decoding, event handling and DOM effects.
- [REQ-string-proof] Prove a guarded slice and a label length limit using exact scalar counts, UTF-8 byte lengths and checked bounds. Account for the relationship between byte and scalar counts. Preserve concrete admission and replay a failing label against the source. Report unsupported content reasoning explicitly. Distinguish proof of safe arithmetic from the availability of host memory.

### Contracts and verification

- [REQ-math] Lift integer inputs and results into arbitrary-precision signed integers in specifications. Keep unbounded intermediate integer arithmetic, including negative values and sums beyond the executable range. Check final ranges at explicit conversions, call arguments and tagged construction. Calls still execute checked bodies. Do not expose the internal mathematical integer as an executable type.
- [REQ-exhaustive] Enumerate signed ranges in ascending mathematical order. Retain the 65,536 assignment limit before precondition filtering, exact union sizes and existing reporting rules for unrepresentable totals. One `u16` or `i16` parameter fits. An additional Boolean or the extra `None` case exceeds the limit. Report incomplete verification without sampling or silently changing proof mode.
- [REQ-symbolic] Establish concrete admission and absence of violations with the exact bounds of each type. Prove conversions, checked intermediate arithmetic, signed division and remainder under the guards that reach them. Preserve inline and modular proof rules, callee admission, contract insufficiency classification and concrete witness replay. Unknown answers, timeouts and failed replay cannot establish success.
- [REQ-review] Store canonical type identities in reviewed signatures and typed expressions. Keep existing reviewed JSON and source baselines usable without regeneration. Compare a source baseline under its existing protection rules, including protected examples. Reject changes to range, signedness, conversion destination, payload order or protected contracts under the original review. Preserve any stricter byte-identity checks requested separately.
- [REQ-reuse] Carry concrete types and conversions through workspace signatures, dependency notifications, project checks, edit previews and proof and code reuse. A change of width or signedness must invalidate every affected result. Source digests, diagnostics and locations must reflect the current text even when aliases have identical semantics. Preserve independent edition 1 sources.
- [REQ-diagnostics] Report the source expression, expected type, actual type or exact offending value, valid range and a checked remedy when applicable. Distinguish invalid literals, incompatible operands, failed conversions and arithmetic traps. Preserve exact signed decimal witnesses in human output and existing structured protocols. Keep source ranges correct after spelling changes.

- [REQ-extended-scope] Apply naming, review, diagnostics, reuse, capability and resource requirements to floats and strings. Protect precision, literal semantics, conversions and text units in reviewed interfaces. Keep integer lifting, integer traps and unsigned termination rules specific to integers. Preserve existing tagged payloads and recursion rules until each additional combination has a defined representation and proof scope. Reject exhaustive runs beyond the existing limit, including unrestricted strings and full floating-point domains.

### Execution and adoption

- [REQ-native] Support the new pure scalar operations in production native C, direct Linux x86-64 and LLVM builds for their existing program subsets. Check operands before unsafe host arithmetic. Define argument widths, sign and zero extension, return representation, tags and payloads at supported public interfaces. Preserve old ABI layouts. Specify rejection of invalid decimal input before narrowing and distinguish errors from clean EOF.
- [REQ-web] Preserve exact integer values in JavaScript and Wasm. Use JavaScript `Number` for values through 32 bits and `BigInt` for 64-bit interfaces. Check intermediate results exactly even when multiplying two 32-bit operands exceeds safe `Number` precision. Use Wasm `i32` and `i64` carriers with declared signedness, explicit narrow bounds and documented host conversion rules. Distinguish raw carrier bits from validation of an external number before conversion.
- [REQ-standalone] Extend the installed pure compiler to cover aliases, unsigned and signed widths, conversions, floating-point readings and Unicode labels. Exercise the scanner, frontend, proof commands and emitted programs independently of the production compiler. Preserve the existing bootstrap routes and verify regenerated scanner data. Do not require unrelated project or backend capabilities to ship a supported subset.
- [REQ-capabilities] Publish a support matrix by compiler, dialect, command, target and ABI. Reject unsupported combinations at the original use before publication. Keep prior outputs intact if any requested target fails. Report source proof, execution, certificate replay and translation validation independently. Wider source support cannot expand a checker's advertised coverage automatically.
- [REQ-tools] Keep the formatter, language server, language reference, bundled guidance and user guides consistent. Show canonical type, range and source spelling where helpful. Preserve navigation for identifiers that resemble type names. Coordinate syntax highlighting with the separate Tree-sitter grammar. Document the two runnable examples and distinguish input spelling from required formatted output.
- [REQ-cost] Compare old programs and width-specific variants in Split. Check equal behavior first on their shared domains and report full-domain work separately. Measure clean builds, unchanged checks and body edits apart. Record compiler and solver time and memory, query size, generated artifact size and execution cost. Collect profiling data separately from timed samples. Set review budgets before measuring changes and document regressions or unavailable counters.

## Testing Decisions

Use the public compiler commands as the primary test boundary. Run the same independently authored programs through the production compiler and installed stage wherever supported. Drive single-file and project commands, inspect human and structured results, then consume the published artifacts as an application would. Use the public editor protocol for unsaved text, hover and navigation that file commands cannot observe.

1. **Naming compatibility.** Extend the shared compiler CLI cases. Accept `bool` and reject `boolean` in signatures and tagged payloads. Accept `boolean` as a function or parameter name. Use `.gilt` fixtures with all integer aliases, a callable `convert` and adjacent comparison operators. Check formatter stability, protected snapshots, expression ranges, test names and public signatures. Compare equivalent programs against the same reviewed inputs.
2. **Unsigned packet length.** Enumerate all 65,536 lengths with an independent oracle. A guarded conversion returns the exact byte through 255 and `None` above it. Remove the guard under the original contract and require a replayable failure at an out-of-range value. Add a Boolean argument and separately check `Option<u16>` as an input. Both exceed the exhaustive limit even with a restrictive precondition.
3. **Signed temperature.** Exhaust all pairs of `i8` readings and adjustments against independently calculated sums. Reject an unguarded addition that exceeds either bound. Test both endpoints of each wider type, one value beyond each endpoint, negative zero, double negation, all divisor sign combinations and both minimum-value operations with minus one. Compare interpreter, exhaustive and symbolic outcomes on common domains.
4. **Contract arithmetic.** Prove a mathematical sum outside the executable range. Move the same operation into an evaluated body and require failure. Test skipped traps, an impossible precondition, an unsafe callee, a weak contract and a solver timeout. Reuse existing modular, tail-call and counterexample cases. Replay concrete witnesses using exact decimal inputs.
5. **Reviewed edits.** Hold the manifest, trusted examples and contracts fixed. Change spelling, width, sign, conversion target and union case order separately. Compare edited and clean results, including diagnostics, cache behavior and restoration. Exercise project JSON, supported JSONL summaries and exit statuses. No test may refresh a baseline to pass.
6. **Independent consumers.** Extend native, tagged ABI, JavaScript and Wasm execution cases with independently computed results. Check sign extension, mixed signed payloads, malformed external values, 32-bit products, values beyond JavaScript's safe integer range and both 64-bit extremes. Inject truncation into a result and its generated runtime check together. The external oracle must still catch it.
7. **Tools and distribution.** Check navigation after longer aliases and malformed declarations. Rebuild the installed stage through the existing bootstrap checks. Run unsupported target combinations against a populated destination and verify that nothing changes. Keep legacy runtime arrays, byte buffers, scoped slices and browser records as compatibility controls.
8. **Cost and evidence.** Reuse Split's paired compiler measurements. Distinguish checks of equal inputs from proofs of different domains. Keep unsupported, failed and inconclusive results visible. A successful sample establishes behavior for that input only.

9. **Rounded readings.** Use independently calculated IEEE reference vectors for halfway cases, adjacent values, cancellation, subnormals, signed zero, infinities, NaNs and conversion boundaries. Adding one to 16,777,216 rounds back to the same value in binary32 and increases it in binary64. Repeat at 2⁵³ for binary64. Reject a faulty threshold policy under the original review and replay the failing bits. Catch an emitter that retains excess precision even if its own runtime check agrees.
10. **Unicode labels.** Run the same independent fixtures through native, JavaScript and Wasm consumers. Include empty input, embedded zeroes, combining marks, emoji, malformed encodings and invalid offsets. A single grinning face emoji counts as one scalar, four UTF-8 bytes and two UTF-16 units. Check an empty terminal slice and reject a one-scalar overrun. Retain a result after releasing its input and repeat under a constrained allocation budget.
11. **Combined application.** Pass a label and reading to the same public policy on native and web targets. Check valid, overlong and nonfinite inputs. Change the length unit and remove the finite guard independently under fixed contracts. Require both faults to be detected. Distinguish the proved policy from execution tests of the host adapters.

## Out of Scope

Decimal arithmetic, arbitrary-precision executable integers, platform-sized integers, unchecked casts, wrapping arithmetic, implicit numeric promotions, bitwise operators and new recursion forms. Transcendental functions, configurable rounding modes, mutable strings, automatic normalization, locale-aware collation, grapheme segmentation and general proofs of arbitrary string transformations are outside this milestone. General user-defined types, nested unions and dynamic collections need separate decisions about layout, ownership, equality and proof cost. This milestone leaves the imperative dialect's storage model unchanged.

Changing the canonical spelling, running new human or model studies, changing frozen protocols, replacing the solver and extending certificate or machine-code checkers require separate decisions.

## Further Notes

The earlier prototype accepted `boolean`, `byte` and `uint64` in type positions and kept short formatted names. Its fixture preserved reviewed contracts, generated output and failure behavior. It did not test `uint8`, signed arithmetic or user preference.

Deliver naming compatibility first. Use the packet example to establish the unsigned rules and the temperature example to establish signed behavior. Floating-point readings and Unicode labels can proceed independently before the combined example. Keep the naming study independent of arithmetic delivery. Review the proposed conversion syntax against existing valid programs before adopting it. A compatibility conflict requires a syntax decision before release.
