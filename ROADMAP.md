# gilt roadmap

## What works today

- Pure functions have checked arithmetic, contracts, examples, `Option` and
  `Result`. The [language reference](docs/language.md) describes the limits
  of exhaustive checks, symbolic proofs and executable validation.
- Native programs support [scoped byte slices](examples/split_buffer.gilt)
  with dynamic bounds. Numeric programs can prove loop invariants and
  termination. File and JSON operations still rely on runtime checks.
- `gilt lsp` navigates local bindings and direct imports, supports rename
  and [checks an unsaved repair](site/src/content/docs/commands.md#verify-an-edit-in-neovim) on request.
  `gilt workspace` rechecks modules after explicit change notifications.
- The [bootstrap compiler](bootstrap/compiler.gilt) rebuilds itself and
  compiles the [pure scanner rules](bootstrap/rules.gilt). A previous
  [stage](docs/profiling.md#bootstrap-checks) can regenerate the production
  scanner and tables without Rust.
- A [reviewed runtime source](docs/language.md) can pin assertions, loop
  contracts and control flow during assignment repairs.
- [Direct tail calls](examples/tail.gilt) use a decreasing parameter.
  The [backend tests](tests/tail.rs) exercise a million steps on small stacks.
- The [Linux packaging workflow](.github/workflows/package.yml) compares two
  clean builds on the same host and a third on a separate runner. It runs an
  example with the extracted binary.

## Verification and language

1. Check independently verifiable certificates and compare full-width
   executable results with independent oracles. Keep unknown results visible.
2. Check lifetimes beyond lexical blocks and across conditional borrows.
   Measure [union calls](docs/union-types.md) against scalar controls.
   Follow the [type spelling experiment](docs/paper-priorities.md#type-names)
   with counterbalanced trials once approved.
3. Add browser strings, typed JSON decoding and more DOM operations.

## Compiler and distribution

- The [standalone compiler](docs/profiling.md#standalone-compiler) proves
  single-file programs and emits native, JavaScript and Wasm applications.
  It checks edition 1 projects and reports source ranges. Keep the Rust
  compiler as an independent check.
- Track retained allocations and clean versus incremental diagnostics on
  large edits. Separate first builds, warm edits and proof costs.
- Check portability on clean machines, review distribution licenses and
  publish release binaries. Audit stale experiments without changing
  historical evidence.

## Separate projects

- [Split](https://github.com/razzeee/language-benchmarks) tracks the remaining
  Blood workloads, compiler scaling, language adapters and application
  maintenance tasks. Move more measurement and dashboard code into gilt.
  Keep reviewed requirements, independent failure cases and archived trials.
- Real energy readings require access to the package energy counter. Fresh
  agent and token trials require explicit approval. Werkli registration
  requires a connected workspace.

See the [research results](docs/paper-priorities.md) for experiments and
the [original plan](PLAN.md) for the transfer demonstration.
