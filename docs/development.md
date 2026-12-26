# Development setup

Run `scripts/dev` from the checkout. It lists tools, checks the PCRE2 header,
reports the host and probes the build and temporary directories with a small
write. Free space describes the filesystem. Check local quotas and storage
policy before large jobs.

The production compiler emits Wasm directly. Standalone Wasm tests need
Clang with the wasm32 backend and multivalue support, plus `wasm-ld`.
The diagnostic checks tool discovery. The tests execute the result.

`scripts/dev` sources your optional Bash settings from
`${XDG_CONFIG_HOME:-$HOME/.config}/gilt/dev.sh` before running a command.
Keep local tool paths there. Set `GILT_Z3` and `GILT_TEST_CVC5` to solver
executables, `SPLIT_ROOT` to a non-sibling Split checkout, and `TMPDIR`
and `CARGO_TARGET_DIR` to absolute paths on a writable filesystem.
The release directory comes first on `PATH`.

```sh
scripts/dev cargo build --locked --bin gilt
scripts/dev python3 -m unittest -v scripts.test_self_host
```

Set `GILT_REQUIRE_WASM=1` to require standalone Wasm execution as CI does.
The comparison tests use the debug compiler in the Cargo target directory.
Set `GILT_REFERENCE` to test a specific production binary.

## Optional profiling

Use [compiler profiles](profiling.md#profile-a-command) for stage timings.
On Linux, `scripts/dev` also looks for `perf`, `valgrind` and `heaptrack`.
Use an optimized binary with debug symbols for stack traces. Keep profiling
runs separate from timing samples. A profiler can change both time and memory.
Check the host's performance counter policy before using `perf`.

For package energy, follow [Split's measurement instructions](https://github.com/razzeee/language-benchmarks#reproduce-a-run).
An administrator must authorize access on hosts with restricted counters.
Leave energy collection disabled if access is unavailable.

## Local tickets

The project tracker is `.scratch/<feature>/`. Save the specification as
`spec.md` and numbered tickets under `issues/`. Use `ready-for-agent` for
new tickets. Keep experiments and reports in `.scratch/experiments/` and
`.scratch/reports/`. Git ignores these local files.

Run `python3 scripts/tickets.py native-builds` to validate the local tickets
and list available work. Add `--dot` to generate a Graphviz graph from the
same files. Arrows point from each blocker to the work it enables.

Use one numbered Markdown file per ticket. Start `01-build.md` with
`# 01: Build`. Include `**What to build:**`, `**Blocked by:**` and
`**Status:**` fields and a checklist of acceptance criteria. Separate blockers
with semicolons, as in `01: Build; 02: Run`, or write `None`.
Use `ready-for-agent`, `in-progress`, `blocked` or `done`. Only ready tickets
whose blockers are all done appear in the work list.
