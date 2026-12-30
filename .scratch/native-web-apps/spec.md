# Build a native app and a website from one gilt project

**Status:** ready-for-agent

## Problem Statement

I can share a search policy between a native program and a browser. I still have to connect the browser controls, manage callbacks and build a separate desktop interface. A stale response can reach the screen even when the policy correctly rejects it. A visitor who follows a search link also needs a useful page before JavaScript runs.

## Solution

Write the state, events, effects and view once in `.gilt`. Build a desktop window and an interactive website from the same project. Let a web server render the same view as HTML for direct visits and ordinary form submissions. Ship a searchable catalog that demonstrates the entire workflow. Use a second, small checklist to show that other applications can use the same controls and event handling.

## User Stories

1. As an application author, I want one project entry point, so that a behavior change reaches both targets.
2. As a developer, I want a runnable starter, so that I can open a window or a page without writing host code.
3. As a component author, I want typed inputs and events, so that the compiler catches a handler attached to the wrong control.
4. As a designer, I want reusable layout and style rules, so that the view adapts to its available space.
5. As a desktop user, I want a resizable native window, so that I can work alongside other apps.
6. As a website visitor, I want ordinary links and forms, so that I can bookmark searches and use browser history.
7. As a visitor on a slow connection, I want the initial results in the HTML, so that I can read them before scripts load.
8. As a visitor with scripts disabled, I want to submit another search, so that I can still use the site.
9. As a keyboard user, I want predictable focus and activation, so that I can complete a search without a pointer.
10. As a screen reader user, I want named controls and announced progress, so that I know when results arrive.
11. As a multilingual user, I want to compose and paste text, so that my query survives editing and submission.
12. As a user, I want to distinguish loading, no matches and failure, so that I know whether to wait, revise or retry.
13. As a user, I want to cancel a slow search, so that its result cannot replace my current view.
14. As a user, I want a newer search to take priority, so that delays cannot change which query wins.
15. As a user, I want to retry a failed request, so that I can recover without retyping the query.
16. As a user, I want the previous results labeled with their query, so that I can recognize them during a failure.
17. As a returning user, I want my display preference restored, so that I do not have to reset it each time.
18. As a privacy-conscious user, I want the app to save only the preference I changed, so that it does not create a local search history.
19. As an application author, I want typed HTTP responses and deadlines, so that I can handle malformed and slow responses explicitly.
20. As a developer, I want to replace the clock, transport and storage in tests, so that I can reproduce a failure offline.
21. As a site operator, I want a documented way to serve pages and assets, so that a direct visit works after deployment.
22. As a maintainer, I want a failed build to identify the unsupported operation, so that I can fix it without losing working artifacts.
23. As a reviewer, I want a contract baseline independent of the implementation, so that a change cannot silently weaken the search rules.
24. As a reviewer, I want separate proof and execution results, so that I can tell which guarantees depend on a host.
25. As a contributor, I want to run the example with the self-hosted compiler, so that I can develop it without Rust.
26. As an existing gilt user, I want my current library and command-line builds to keep working, so that I can adopt application support separately.

## Implementation Decisions

- [REQ-project] Add an opt-in application entry to the project model. The public build command accepts native and web targets separately or together. Generate host startup, bindings and assets. The author supplies the same `.gilt` view and behavior for both, with no handwritten host glue or target-specific controller.
- [REQ-state] Give an application an initial state, typed messages, a pure update that returns the next state and requested effects, and a pure view. Process messages in order. Commit state and its view before delivering any effect completion. Diagnose mismatched messages, properties and handlers at the source expression.
- [REQ-components] Support reusable components with stable identities, rows, columns, spacing, wrapping, scrolling, text, editable fields, buttons, switches, progress, lists, links and status. Share style choices for type, color and spacing. Preserve focus and selection across unrelated updates. Reject duplicate sibling identities before replacing a working view.
- [REQ-desktop] Produce a Linux x86-64 executable that opens a native window without a browser, webview or local UI server. Support resize, text composition, clipboard editing, keyboard and pointer input, and orderly close. Document system dependencies. A missing display must produce an actionable startup error.
- [REQ-web] Produce deployable HTML, CSS and browser assets. Use semantic forms, labels, lists and links. Keep submitted queries in navigable URLs and restore the correct view on back, forward and reload. Preserve browser defaults for opening links. Display untrusted text literally.
- [REQ-server] Provide a gilt HTTP handler and runnable server for the catalog route and assets. Render the shared view per request, escape text and attributes, encode query values, and isolate concurrent visitors. Support ordinary GET submissions without scripts. Return a useful error page and appropriate status for invalid input, unknown routes and upstream failure.
- [REQ-resume] Attach browser handlers to the server result once. Preserve edits and focus made before startup. Do not repeat the initial search. On incompatible page and client versions keep the ordinary form usable and report the mismatch.
- [REQ-access] Expose names, roles, state and status changes through platform accessibility interfaces. Provide visible focus, logical tab order, keyboard activation, readable text at increased scale and usable layouts at 320 logical pixels. Respect reduced motion for progress indicators.
- [REQ-effects] Reuse the versioned runtime services, task scopes and browser adapters for bounded HTTP GET, typed JSON, deadlines, cancellation and preferences. Declare capabilities and limits. Restrict destinations to the configured catalog service. Reject unsupported services before publishing a build. Permit controlled replacements for tests.
- [REQ-search] Ship one catalog project with idle, loading, results, no matches, failure, cancellation and retry. Submit multilingual text unchanged. Decode bounded records with exact identifiers. Keep the last accepted results and their query together until another valid success, including an empty result, replaces them. Retry uses the failed query with a fresh ticket.
- [REQ-order] Reuse the reviewed search contract. An accepted start advances the epoch and activates its ticket. At the maximum epoch reject the start without issuing work or changing state. Cancel deactivates the ticket. Only the first completion for the active ticket may publish or end loading. Treat timeout and decode failure as failures. Ignore obsolete successes and failures, including callbacks from a previous mount.
- [REQ-cleanup] Cancel superseded work, close request resources and timers, and detach handlers on disposal. A late host callback cannot revive a disposed application. Remounting or reopening must not multiply requests.
- [REQ-storage] Persist a compact display preference through an app-scoped native file and origin-scoped browser storage. Validate the stored value. Fall back to the default on missing or corrupt data. Keep the app usable and report failed writes. Never save queries or results in preference storage.
- [REQ-proof] Pin transition signatures and acceptance rules in an independently reviewed contract baseline. Prove the decision to issue work and publish or ignore each completion over the full admitted domain. Reject weakened contracts, unresolved obligations and timeouts. Distinguish source proofs from evidence for the compiler, renderer, host services and scheduling.
- [REQ-build] Deliver the workflow through the self-hosted compiler without a Rust fallback. Record the compiler, source identity, target, services, limits and proof outcome for each build. Check the reference compiler separately where supported. Report unsupported combinations explicitly. Publish all requested outputs together or preserve the previous build. Keep existing native, library, JavaScript and Wasm workflows compatible.
- [REQ-checklist] Build a second application using the public component API. Four independent switches update progress. Enable publication only when all four are on. A subsequent change clears publication. Run it on both targets without changes to either host.
- [REQ-evidence] Provide a starter, runnable instructions, documented target support, editor diagnostics and a repeatable public build and interaction test. Record each target's observed results and missing prerequisites. Require both real hosts for a parity claim.

## Testing Decisions

Use one public acceptance boundary. Build an unmodified project with the installed compiler, launch the emitted desktop application and serve the emitted site. Drive both with the same user actions and independent expected observations. Use platform accessibility controls and ordinary browser events. Inspect HTTP responses directly for the no-script case. A passing test observes results, requests and errors without depending on widget classes, generated code or internal state.

1. Extend the existing offline browser search and two-source loopback tests. Use a scripted catalog and clock to hold A, finish B, then release A as either a success or failure. Only B may appear. Cancel, retry, time out, close and reopen. Check request counts, resource release, focus, announcements and the last accepted query after each action.
2. Reuse the search history and contract checks for duplicate completions and the maximum epoch. Introduce a faulty transition that accepts a canceled ticket, then separately weaken its contract. Both must fail under the original trusted inputs. Keep the expected actions independent of emitted policies.
3. Extend the reading application fixtures for malformed records, oversized replies, large identifiers, combining text and markup-like strings. Exercise missing, corrupt and unwritable preference storage across restarts. Confirm rendering and persistence independently on both hosts.
4. Request two distinct searches concurrently. Check status, escaped HTML and isolation with scripts off. Enable scripts after editing the field. Check focus, history, a single request per submit and recovery from stale assets.
5. Run the checklist and catalog with keyboard and pointer, at narrow widths and enlarged text. Record visual evidence and accessible names, states and announcements on both platforms. A command-line runner or a JavaScript engine alone cannot establish UI support.
6. Extend mixed-target build tests with a bad handler and a native-only service requested on web. Check source spans, human and structured diagnostics, exit status and unchanged previous outputs. Run existing non-application controls and compare supported compiler paths.

## Out of Scope

The first delivery targets Linux x86-64 and browsers. macOS, Windows, mobile, a custom GPU renderer, a general database library, arbitrary server frameworks and parity with every Blood package require separate decisions. The proof does not cover the operating system, network, DOM, scheduling or generated machine code.

## Further Notes

Blood's [native checklist](https://github.com/anomalyco/blood/blob/dev/pkg/ui/examples/checklist.blood) and [browser host](https://github.com/anomalyco/blood/tree/dev/pkg/ui/web) set the minimum for sharing an interactive application. Semantic HTML and server rendering address ordinary websites as well. This milestone establishes application behavior on the named targets. Broader platform support remains open.

Build on the local browser applications, concurrency, standard library and native build work. Their completed examples exercise separate parts of this workflow. They do not establish that one project already runs in both interfaces.
