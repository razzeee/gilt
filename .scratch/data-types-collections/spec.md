# Define application data types and collections in gilt

**Status:** ready-for-agent

## Problem Statement

A developer can return one scalar or a tagged scalar result from a pure function. Related fields often travel as separate arguments. The browser record workflow handles a limited set of shapes. Representing a typed inventory, its errors and a variable number of entries currently requires parallel arrays or host code.

## Solution

Introduce named records, tagged enums, finite nesting and generic functions. Add bounded growable lists and ordered maps for applications. Demonstrate an inventory that applies a checked quantity adjustment, distinguishes a missing item from zero stock and preserves the previous state on failure.

## User Stories

1. As a library author, I want named records, so that callers cannot confuse unrelated values with identical fields.
2. As a caller, I want named field construction, so that I can see which value sets each field.
3. As a domain author, I want an enum with distinct payloads, so that errors carry the data needed for recovery.
4. As a maintainer, I want exhaustive matching, so that adding a case exposes callers that need changes.
5. As a developer, I want nested records and results, so that an operation can return an updated item or a typed failure.
6. As a reviewer, I want to state relationships between fields, so that separately correct values cannot violate a joint invariant.
7. As a library author, I want a generic lookup function, so that I can reuse it without erasing element types.
8. As an application author, I want a growable list, so that the input size need not be known at compilation.
9. As a developer, I want to iterate in a documented order, so that repeated reports produce the same output.
10. As an inventory operator, I want missing keys distinguished from zero stock, so that I can report the right error.
11. As a user, I want a failed update to leave the inventory intact, so that I can correct the request and retry.
12. As a reviewer, I want changes to public layouts and variants detected, so that old consumers cannot silently read new data.
13. As a verifier user, I want explicit proof bounds, so that I know whether a result covers larger collections.
14. As a browser developer, I want typed values to survive a host round trip, so that native and web applications agree.
15. As a compiler user, I want a limit on generic expansion, so that an accidental recursive specialization cannot exhaust the build machine.

## Implementation Decisions

- [REQ-records] Add nominal immutable records with named fields, construction, field selection and value updates. Require every field exactly once. Diagnose duplicate, missing, unknown or mismatched fields at their use. Preserve existing flat browser record workflows and scalar programs.
- [REQ-enums] Add nominal tagged enums with empty or typed cases. Require exhaustive matches and reject duplicate or impossible cases. Evaluate only the chosen arm. Preserve case identity for equal payloads and keep existing Option and Result interfaces compatible.
- [REQ-nesting] Permit finite composition of records, enums, Option and Result. Reject cyclic by-value layouts with a declaration chain. Define equality field by field and case by case only for supported operands. Avoid implicit conversions between nominal types or serialized shapes.
- [REQ-generics] Support explicitly parameterized records, enums and functions with concrete call-site instantiations. Start with operations valid for every permitted argument. Reject ambiguous inference, unsupported operations and unbounded expansion. Share identical instantiations within a build and report the expansion chain on a configured limit.
- [REQ-list] Provide typed lists with checked length, capacity, append, lookup, replacement, removal and ordered traversal. Define zero length and invalid index outcomes. Keep mutation in the application runtime. Prevent structural mutation while a live view could be invalidated. Preserve contents on refused growth.
- [REQ-map] Start with ordered maps keyed by integers and, when available, immutable strings. Specify numeric order and lexicographic Unicode scalar order without normalization. Distinguish insertion from replacement, absent keys from stored zeroes, and remove from lookup. Expose prior values and iterate in key order. Exclude floating-point keys.
- [REQ-bounds] Require explicit item and storage limits for dynamic collections. Account for nested allocations, temporary growth and checked size arithmetic. Apply owner transfer and view rules to elements and containers. Keep operations atomic on capacity, decoding or validation failure. Define cleanup for partial construction.
- [REQ-proof] Prove relational contracts over fields and matched variants. Extend exhaustive domain counting by products and sums with the existing limit before filtering. Start collection proofs with bounded read-only lookup and one bounded inventory update against a functional model. State the bounds, admission and exact operation proved. Keep mutation, allocator behavior and unsupported generic reasoning explicit.
- [REQ-review] Protect names, fields, order, type arguments, tag identities, collection bounds and relational contracts in reviewed interfaces. Recheck affected callers and specializations after edits. Preserve old snapshots for unchanged legacy types. Report concrete counterexamples using named fields and cases.
- [REQ-interfaces] Define versioned representations for supported native, JavaScript and Wasm exports. Specify layout, ownership, length, tag and validation rules. Reject unsupported exports before publication. Preserve old scalar and tagged ABIs. Check external values before constructing a typed result.
- [REQ-inventory] Deliver an executable inventory with add, lookup, adjustment, removal and a sorted report. Reject underflow, overflow, unknown keys and full capacity without changing other items. Report policy proof separately from runtime storage tests.
- [REQ-tooling] Exercise both compiler paths and document support by operation. Include formatting, source ranges, editor navigation, safe rename and runnable examples. Measure specialization count, build time, artifact size and retained storage in Split against a fixed-array control.

## Testing Decisions

Use compiler commands, reviewed project edits and independent consumers of emitted programs. Extend tagged ABI, browser record, workspace invalidation and finite-domain tests.

1. Construct similar nominal records, swap fields, add an enum case and change a generic argument. Require the precise mismatch under unchanged reviews. Check a relation violated by individually valid fields.
2. Compare small nested domains with an independently enumerated set. Cross the exhaustive limit by one case and require an incomplete result. Force cyclic layouts and runaway specialization.
3. Replay deterministic inventory edits against a separately written ordered model. Include duplicate keys, removal, zero stock, exact capacity and failed growth. Check all entries after every failure.
4. Round-trip nested values through independent hosts. Change a tag, length or field width and require rejection before mutation. Compare edited diagnostics and output with a clean build.

## Out of Scope

Inheritance, unrestricted recursive layouts, higher-kinded types, general trait resolution, unordered iteration guarantees, arbitrary mutable collection proofs and a stable external layout for every generic type.

## Further Notes

Start with records and enums over existing scalars. Dynamic storage depends on the ownership milestone. String keys depend on core Unicode semantics. Typed JSON belongs to the application runtime and browser work. Neither is required for the initial numeric inventory.
