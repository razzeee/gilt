# GNU/Linux x86-64 default decision

NO SWITCH. Keep the production compiler as the default. The
[standalone trial](development.md#try-the-standalone-linux-compiler)
requires `--trial` and an explicit `stage/gilt-driver` path. Keep the
previous signed archive, manifest, signature and trusted verifier. To
reinstall that compiler, use its revision and a separate prefix without
`--trial`. No other host changes its default.

## What blocks a switch

The [pinned inventory](development.md#compare-an-installed-stage) covers
`3ba8704bca6c9e6160d8b2c20406d68f8b2422aa`. By `3f42fd5e`, production
had added `baseline --view FILE` and `runtime --review FILE`. The pinned
`build --view FILE` case covers neither change. Review the new commands,
their option combinations and rejections against release help, target
listings and the language reference. Repeat the review for later changes.
Keep the old results with their original revision. A new pin needs its own
reviewed expectations and fresh runs.

### Compare the release inventory

Run these commands in a clean checkout with the historical production inputs:

```sh
python3 scripts/release_inventory.py > release-inventory.json
python3 scripts/release_inventory.py --check release-inventory.json
```

The inventory records the checkout commit and compares the production
source files, build inputs, bundled skill and language reference with
`00c98953767549dbf133ae5fb34121e8273cddfd`. The only change to these
inputs since `0ac474e2` was the switch to `GPL-3.0-only` in `Cargo.toml`.
The release expectations stayed the same. A scripts-only commit can reuse
the same source identity. Generate a new inventory for that commit.
The check rejects a report from another checkout revision or a change
to the production inputs.

The current trial adds `VERSION` and changes the Cargo metadata and build
script. The historical inventory rejects these inputs. Trial comparisons
record the checkout revision, compiler version and a digest of the protected
inputs including `VERSION`. They require clean inputs and matching committed
versions in `VERSION`, `Cargo.toml` and `Cargo.lock`. This identifies the
trial without extending the historical review to it.

Each command, target and rejection has an unchanged, revised, new or
superseded expectation. Superseded rows point to their replacements.
Every active row starts untested on both stages. Exit 0 means the saved
expectations match. It provides no comparison result or maintainer approval.

### Compare web integers

Run both web builds with Node on `PATH`:

```sh
python3 scripts/release_web.py --c "$C_STAGE/gilt-driver" \
  --direct "$DIRECT_STAGE/gilt-driver" > release-web.json
```

Exit 0 requires both stages to build `scripts/release_integers.gilt` with
`--target web` and with `--target web --emit module` against fixed JSON
contracts. The check compares each manifest with the inputs, stage and
module. The Node caller checks all eight signed and unsigned identities,
including invalid inputs. It expects `Number` through 32 bits and `BigInt`
at 64 bits.

Production records `es-module` in the web artifact's `abi` field and
prints a JSON build summary. The installed standalone driver records
`gilt-js-v2` and prints a human-readable report by default. The script
checks the installed format. Matching Node results establish agreement
on the tested calls only. The manifests and build reports still differ.

Keep earlier reports that rejected the first `i8` declaration and skipped
the caller. The separate `diagnostic` build runs the caller with `--subset`
for `u8`, `u16` and `u64`. It cannot satisfy either inventory row.
The runner must record which backend built each stage.

### Check standalone web restrictions

For `i8`, `i16`, `i32`, `i64` and `u32`, export a function that returns
a scalar parameter directly. Contracts can compare two parameters for
equality. An `ensures` clause can also compare `result` with a parameter.
Call the export from JavaScript. Check failures with `--json` and verify
that none publishes new output or changes an existing build:

- Test each restriction separately: safe arithmetic such as `x + 0`,
  a checked conversion, a call from gilt, a non-equality clause such as
  `ensures result <= x;` and a result-only clause such as
  `ensures result == result;`. Require a passing source proof followed
  by web target rejection in each case.
- Use an unsupported tagged payload such as `Option<i32>`. Require
  source rejection at the payload type.
- Negate an unrestricted `i8`. Require proof failure with `x = -128`.
  Separately, change a contract against the fixed baseline and require
  proof failure for the contract change.

These standalone restrictions leave the production expectations intact.
Require checked integer conversions on native C, web and Wasm. Build a
`u32` identity for native and web separately. Both builds must pass.
The combined native and web build must reject it at `u32`.

### Compare the combined byte build

For the combined native and web byte identity build, use
`node scripts/release_integers.mjs --byte OUT/program.mjs`. Keep the
pinned caller and its results separate.

Run the combined build on both relocated installations with:

```sh
python3 scripts/release_bytes.py --c "$C_STAGE/gilt-driver" \
  --direct "$DIRECT_STAGE/gilt-driver" > release-bytes.json
```

The check uses fixed identity contracts and records the stage digests,
build manifests and output streams. Exit 0 requires both native and web
callers to return all 256 bytes on both stages. The runner must establish
which backend built each stage. This report grants no promotion credit.

### Check project creation

```sh
python3 scripts/release_init.py --c "$C_STAGE/gilt-driver" \
  --direct "$DIRECT_STAGE/gilt-driver" > release-init.json
```

The six `init` forms cover the default edition and `--edition 1` with
human, JSON and JSONL output. Each runs in the current directory and with
an explicit path. Exit 0 requires both stages to create the expected
project and reject an existing `gilt.json` without changing it. The runner
must establish which backend built each stage. The report leaves the
promotion decision unchanged.

### Remaining evidence

Production commands, targets and rejections still lack passing comparisons.
For each gap, use the report's `follow_up` entry to find the required
observation in `checks`. Add an independent test and run it on both
relocated stages. A passing shell retirement check leaves the production
gaps open.

We also lack a qualifying clean trial, separate release results for the
Rust-free `bootstrap` job and the reference `check` job, and maintainer
review. Record the revision, archive digest, reviewer, date, findings and
decision with the evidence. Review cold build and repeated edit time and
memory separately. Check the external tools and libraries needed for each
advertised workflow. Rehearse restoring the previous compiler on the clean
host and verify that the project and default launcher stay unchanged.

## Inspect local evidence

Run this in a trusted checkout at the proposed release commit. Put the
two comparison reports in one directory as `c.json` and `direct.json`.
Use `--require shell_retirement --builds` for each comparison. This checks
for an old shell and collects both inventories. `--require default_promotion`
skips standalone workflows, including both `preview --workspace` forms.
Retain reports even when the comparison exits 1. Use the production binary
digest from the pinned build record.

```sh
python3 scripts/linux_default.py "$REPORTS" --sha256 "$PRODUCTION_SHA256"
```

The command prints JSON and exits 1. It rechecks recorded observations
against the reviewed fixtures and compares the inventory, test links,
follow-ups, checks and blockers with the recomputed report. A stale report
needs a fresh run. Under `blockers.comparisons`, inspect `shell_retirement`
and `default_promotion` separately for `c` and `direct`. An empty group
of gaps only describes the observations in that report. Check the release
and driver blockers too.

The installed JavaScript module can pass its `Number` tests and fail
the pinned `BigInt` caller. That leaves `web module javascript`
`incompatible` for promotion. A missing caller result invalidates the
comparison. The command cannot approve a release or change a launcher.

To check artifact provenance too, add `--archive-sha256 "$ARCHIVE_SHA256"`
and `--record-sha256 "$RECORD_SHA256"`. Obtain these digests separately
from the verified release manifest and a trusted runner record. Without
both, the comparisons only diagnose gaps.

The runner's `results.json` must identify `host` as
`x86_64-unknown-linux-gnu`, `revision` as the full checkout commit and
`archive_sha256` as the verified archive digest. Its `results` object
must contain `bootstrap`, `check`, `clean_trial`, `c` and `direct`.
Each result needs `status` and the `sha256` of its own artifact. Keep
`bootstrap.log`, `check.log` and `clean_trial.log` beside the two reports.
Only `passed` qualifies. Any failure, skip, missing result, reused artifact
or digest mismatch blocks a switch. For each comparison, `passed` means
the shell retirement command exited 0. Promotion still needs its own
complete inventory.

For `c` and `direct`, the runner must also record:

- `backend`, the route used to build the stage, matching the result key.
- `driver`, the resolved absolute path to the relocated `gilt-driver`.
- `stage_sha256`, the digest computed by `installed_builds.stage_digest`
  on that installation before comparison.
- `shell_absent`, set to `true` only after checking that no sibling `gilt`
  entry exists, including a dangling symlink.

The runner must trace both installations to the recorded revision and
verified archive. Check the route during construction. A `--backend`
argument inside a test selects an output backend and cannot identify the
compiler that ran it. The gate checks recorded paths and build digests
against the reports. Both paths and stage digests must differ. Reformatting
a report changes its file digest without establishing another stage.

The runner must verify job completion, the clean environment and the
origin of each stage. The local check verifies log digests and relies on
the runner for job outcomes. It accepts no maintainer approval flags.
