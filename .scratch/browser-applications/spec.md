# Build a browser application with typed data and checked state transitions

**Status:** ready-for-agent

## Problem Statement

The browser search demonstration proves when a response may update the page. Handwritten JavaScript still owns the query, payload decoding, promise callbacks and DOM updates. A developer can prove a policy and still render a stale result, lose a large integer or display malformed data.

## Solution

Extend the existing web build and view bindings so a small search application can accept text, decode a typed response, call a checked transition and update the page. Keep browser effects outside the scalar proof unless explicitly modeled. Make failures observable and preserve the last valid view.

## User Stories

1. As a user, I want queries in my language, so that accents and non-Latin text survive input and display.
2. As a developer, I want specified string length and slicing units, so that a character is never split accidentally.
3. As a policy author, I want checked text lengths passed to scalar policies, so that a limit uses the same units as the browser.
4. As an API consumer, I want typed record decoding, so that missing or invalid values fail before state changes.
5. As a developer, I want optional and nullable fields distinguished, so that an absent value cannot silently become an empty string.
6. As a user, I want exact large identifiers, so that selecting a result opens the intended record.
7. As an integrator, I want failures to identify the field or array item, so that I can diagnose a changed API.
8. As an application author, I want checked input and click bindings, so that I can submit and cancel searches without handwritten dispatch logic.
9. As a keyboard user, I want ordinary form and focus behavior, so that I can operate the application without a mouse.
10. As a screen reader user, I want loading and error states announced, so that updates are understandable without seeing the page.
11. As a user, I want old responses ignored after cancellation or newer searches, so that the page reflects my latest request.
12. As a developer, I want listeners released on unmount, so that remounting does not duplicate requests.
13. As a reviewer, I want data shapes and transition contracts protected, so that an implementation edit cannot change the approved interface.
14. As a browser developer, I want a runnable example and clear assurance claims, so that I know which behavior was proved and which was tested.
15. As a maintainer, I want existing web builds preserved, so that adopting richer bindings is optional.

## Implementation Decisions

- [REQ-text] Add immutable browser text values to the existing web frontend. Specify Unicode scalar indexing, equality without implicit normalization, concatenation, empty strings, checked slicing and invalid surrogate rejection. Preserve embedded zeroes and distinguish scalar counts from UTF-8 bytes and UTF-16 offsets.
- [REQ-text-policy] Expose checked text length to existing scalar policies and return typed failures for invalid ranges. Keep arbitrary string equations outside the prover. Reject unsupported proof expressions at their source span.
- [REQ-records] Decode JSON text into declared immutable records with required strings, booleans and bounded integers. Reject duplicate keys, missing required fields, unknown fields by default, invalid syntax and lossy numeric conversions. Support exact `u64` through a documented canonical decimal string representation.
- [REQ-collections] Add explicitly optional and nullable fields and bounded lists of records. Distinguish missing, null and empty values. Enforce input size, nesting and item limits. Return a structured error containing the field path, expected type and reason without echoing the full payload.
- [REQ-contracts] Include public data shapes, field types, limits, optionality and transition contracts in reviewed interface checks. Diagnose incompatible changes without replacing the snapshot. Continue to accept unchanged legacy scalar and record workflows.
- [REQ-views] Extend typed view operations to read and set form values, disabled state, text, accessible status and list items. Use text nodes for untrusted text. Validate all operations and targets before mutating a view. Preserve existing `hidden`, `aria_pressed` and `aria_sort` behavior.
- [REQ-events] Bind input, submit, click and cancellation to typed handlers. Preserve keyboard submission, focus and explicit default-action policy. Return a disposal operation that removes listeners, prevents duplicate handlers and invalidates outstanding callbacks.
- [REQ-lifecycle] Reuse the reviewed search start, cancel and finish decisions. Capture the issued ticket, decode before publication and apply state and payload together without an asynchronous gap. Ignore stale success, stale error, duplicate completion and callbacks after disposal, including after remount. Reject epoch overflow.
- [REQ-application] Deliver a runnable search application with a local deterministic data source, empty, loading, success, empty-result, error, cancel and retry states. Keep the last accepted results on failed decoding. Provide a replaceable request adapter and document its responsibilities.
- [REQ-build] Use existing web artifact selection and manifests. Report checked scalar obligations separately from decoding, event and DOM tests. Reject unsupported target combinations before publication. Preserve existing native, JavaScript and Wasm programs and keep source diagnostics attached to the original input.
- [REQ-accessibility] Verify keyboard-only operation, focus retention, accessible names, live status and narrow layouts in a real browser. Include reproducible visual evidence for the example and accessible status checks in the maintained test workflow.

## Testing Decisions

Compile through the public web command and import the emitted module from an independent browser host. Extend the existing view, checked record and search lifecycle cases. Use a controllable request adapter to order completions. Never depend on a public network response.

1. Round-trip multilingual and combining text, emoji, empty values and markup-like strings. Check length and slicing against independently enumerated scalars. Confirm markup remains literal.
2. Decode independently authored valid and malformed payloads, including duplicated escaped keys, oversized lists, invalid surrogates, maximum `u64`, one beyond maximum and integers beyond exact JavaScript number precision. Check error paths and unchanged state.
3. Change a field type and weaken a transition separately under the original reviewed interface. Require rejection. Exercise behavior outside the proof with actual JavaScript and DOM consumers.
4. Submit, cancel, retry and remount using real keyboard and pointer events. Deliver responses in reverse order and repeat them. Check displayed text, focus, accessible state, listener counts and absence of duplicate requests.
5. Repeat legacy web, mixed-target and Wasm controls. A failed view build must leave existing outputs intact.

## Out of Scope

A general JavaScript framework, arbitrary HTML injection, a networking stack, unrestricted JSON schemas, native string ABI changes, full Unicode normalization, arbitrary TypeScript support and formal verification of the DOM or asynchronous scheduler.

## Further Notes

The application is the acceptance example. Publish which decisions the solver checked and which behaviors the browser exercised. Keep the original demonstration and its historical evidence available for comparison.
