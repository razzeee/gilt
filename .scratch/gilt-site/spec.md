# Show how gilt catches a broken agent change

## Problem statement

I review code written by agents. A test passes, but I still need to know
whether the change broke a rule the test missed. Before I install a new
language, I want to see what its compiler can tell me about that change.

The current homepage asks me to start with a correct function and break it
myself. The tutorial ends with one file. The review guide assumes I already
have a committed project with protected contracts and independent examples.
It opens with search induction before it explains how to check my patch.
Finding the missing steps means searching a command reference that also
covers building the compiler.

## Solution

Show a checkout mistake on the homepage. The store promises free shipping
on orders of $50 or more. An agent removes the equals sign from the
comparison in the function body. The $60 test passes. The proof fails at
$50. Show the failing input and the repair before asking visitors to install
anything.

Use the same example to explain why the reviewer must protect the contract.
If the agent changes both comparisons, a proof of the new contract can pass
while the customer still pays for shipping. Let readers reproduce the bug
locally, turn the repaired file into a project and check a patch against a
reviewed commit. Give experienced reviewers a direct link to the review guide.

## User stories

1. As a reviewer, I want to see the mistake before installing gilt, so that I can decide whether to try it.
2. As a visitor, I want to know that gilt is an experimental programming language, so that I understand what adopting it involves.
3. As a reviewer, I want to compare the contract with the edited expression, so that I can identify the change.
4. As a developer, I want to see the passing test, so that I can explain why it missed the bug.
5. As a developer, I want to see the failing input and expected result, so that I can reproduce the mistake.
6. As a reviewer, I want to know which inputs the proof covers, so that I can judge the repair.
7. As a reviewer, I want to see a proof pass for the wrong rule, so that I know why the original requirement matters.
8. As a visitor, I want to recognize recorded output, so that I know where to run the example myself.
9. As a new user, I want to check my compiler and solver installation, so that I can diagnose a missing tool.
10. As a returning user, I want to skip setup, so that I can run the example immediately.
11. As a learner, I want to run the test separately from the proof, so that I can compare their results.
12. As a learner, I want to distinguish an incomplete proof from a violation, so that I know whether gilt found a failing input.
13. As a developer, I want to add a test at exactly $50, so that the original rule has an independent check.
14. As a developer, I want to move the example into a project, so that I can follow the review guide without guessing where files belong.
15. As a maintainer, I want to review the protected inputs before committing them, so that I know what the next check will trust.
16. As a reviewer, I want to save the base commit before edits, so that I can compare each patch against the same requirement.
17. As a reviewer, I want to distinguish a broken body from a changed contract, so that I can request the right correction.
18. As a reviewer, I want to check a valid repair against the original commit, so that I can accept it without replacing the baseline.
19. As an experienced user, I want direct access to review instructions, so that I can skip the tutorial.
20. As a language learner, I want a link from the checkout rule to the contract guide, so that I can write my own rule.
21. As a returning reader, I want old bookmarks and search results to reach the intended task, so that I can reuse saved instructions.
22. As a developer, I want to find commands by task, so that I can check my project without reading compiler build instructions.
23. As an evaluator, I want to inspect benchmark methods and results together, so that I can judge a comparison.
24. As a keyboard user, I want visible focus and reachable links, so that I can follow the guide without a mouse.
25. As a reader on a phone, I want to read the diagnostic in either theme, so that I can inspect the failure without relying on color or scrolling the page sideways.

## Implementation decisions

### Homepage

- [REQ-home] Use the existing Astro and Starlight deployment. Give the site root to the homepage and the checkout tutorial its own address. Introduce experimental gilt and the checkout mistake before any setup instructions.
- [REQ-example] Show a complete, copyable function with its unchanged contract, faulty comparison and $60 test. Label the recorded test and proof results separately. Show the failing expression, the replayed $50 input, the expected free shipping and the actual denial without requiring interaction.
- [REQ-limits] Show the repaired comparison and explain that the proof covers every unsigned 64-bit total for this function. Explain that changing both comparisons can satisfy the altered contract while violating the store's rule. Keep the independent boundary test separate from this demonstration.
- [REQ-actions] Make "Run this example locally" the primary link and "Review an agent's change" the second. Link to Split for benchmark results and methodology. Keep measurements in Split.

### Documentation

- [REQ-start] Open the tutorial through Docs. Offer setup checks for gilt and Z3 and a way to skip installation. Identify the compiler used and its prerequisites. Avoid implying that a trial release supports an untested workflow.
- [REQ-proof] Start with the same broken checkout example in a .gilt file. Run samples separately, prove the function, repair only the body, repeat the proof and add an independent $50 test. Pair each step with the expected result. Distinguish a timeout or unknown result from a failed or successful proof.
- [REQ-project] Follow the tutorial with a project guide. Show initialization, file placement, the manifest, protected contract snapshots and independent examples at $49, $50 and $51. Verify the repaired project and commit it before any candidate edits.
- [REQ-review] Begin the review guide with project prerequisites and a link to project setup. Pin the compiler independently. Save the reviewed Git revision before edits and use it for trusted verification and reviewed comment checks. Compare independent patches for a broken body, a weakened rule and a valid repair. Explain each outcome without refreshing the baseline. Retain the advanced induction material after checkout.
- [REQ-find] Group the tutorial and project setup under Start here, review and contracts under Guides, and commands under Reference. Link the first explanation of the contract to the contracts guide. Index checking, proving, building, editor setup and continuous integration by task. Link to the language reference. Keep search, the theme switcher, GitHub and Benchmarks accessible.
- [REQ-links] Preserve existing guide and reference addresses and section links. Keep the four former homepage bookmarks for writing, breaking, repairing and installing usable through visible links to the corresponding tutorial content. Update internal links and the README to go directly to their intended destinations.
- [REQ-access] Follow the Royal decree design guide. Pair the gavel with its sound block. Use live headings, text labels for results, visible keyboard focus and readable syntax colors in both themes. Confine horizontal scrolling to long code blocks.

## Testing decisions

Check what readers can reach and reproduce. Avoid assertions about component
names, markup structure or the order of CSS rules.

- [REQ-site-check] Use the existing documentation build and serve its output under the GitHub Pages base path. Follow both homepage actions, the guide sequence, search, task links and old bookmarks. Check keyboard navigation and phone and desktop layouts in light and dark themes. Check normal text at 4.5:1 and large text, focus indicators and meaningful graphics at 3:1 or better.
- [REQ-cli-check] Run the published instructions in a clean directory with the stated compiler and Z3. Compare output and exit status with the store's rule. The $60 sample must pass and the original proof must fail at $50. The repair must verify. For $49, $50 and $51 the expected results are false, true and true. Check the altered contract in isolation before checking the patch against the trusted project. Require rejection of both faulty patches and acceptance of the repair against the same base. Follow the existing project verification tests that use a trusted Git revision.
- [REQ-reader] Before publication, ask a developer unfamiliar with gilt to identify the failing order, reproduce it and reject the changed rule using the guides alone. Revise any step that needs a hint and repeat that step.

## Out of scope

This release excludes a browser playground, a new hosting service, compiler
changes, new benchmarks and a full rewrite of the command reference. Keep
the current language reference and contributor documentation in place.

## Further notes

Release the homepage and guides together after the checks pass. Later work
can separate standalone compiler builds, target guides and editor setup one
topic at a time. Preserve deep links and check search after each move.
