# Collection stress pilot

Eight distinct lifecycle-related body edits, two independent sessions per task
and arm (Rust, Roc RC1, Verus). These are Aileron-inspired maintenance rules,
not eight shipped daemon features. Use actual variable-length lists; IDs are
represented by u64, not strings. Cap each input at 64 elements. All outputs
are ordered lists. No source-language restrictions on algorithms other than a
pure, single function body, no I/O, bypasses or external dependencies.

Each first proposal is checked on both public and withheld cases. Give one new
session a repair attempt after a public build/test/proof rejection; send only
the first proposal and public diagnostics. Never use hidden failures as repair
feedback. No resampling failures. Report first and final acceptance, compilation,
incorrect executions, unproved proposals and infrastructure failures separately.
Run Verus with verification disabled as a *diagnostic only* when a proof fails.
Passing finite cases in this mode is not a success or a universal guarantee.

Before sessions: check every language reference on both corpora and reject a
wrong empty output. Freeze hashes for task source, harness and transport.
All arms see prose and examples; Verus also sees its protected recursive
functional spec. Common count-in-prefix helper available to every arm.
Compilers run in a filesystem/network sandbox. Fresh one-step tool-denied
gpt-6.2-astra/medium sessions. A deterministic public and independent hidden
corpus covers duplicates, missing/unknown IDs, order, empty/capped inputs,
sentinels and u64 boundaries. No throughput/integration or population-rate claim.
