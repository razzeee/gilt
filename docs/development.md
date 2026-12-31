# Development setup

Run `scripts/dev` or `scripts/dev doctor` from the checkout. It lists tools,
reports the host and shows the build and temporary directories. Before
each command the wrapper writes and syncs a small file in each directory.
A successful write does not guarantee space for a build. Check local
quotas and storage policy before large jobs.

The C seed build and smoke check need Bash, Python 3, GCC, binutils, libc
development headers, a POSIX shell, GNU coreutils, diffutils, sed and Z3.
Run a focused regression at the checkout root while you edit:

```sh
scripts/dev doctor test
scripts/dev python3 -m unittest -v scripts.test_dev
```

`scripts/dev doctor bootstrap` runs Z3, GCC and Node.js and compiles and
links a small Wasm module with Clang's wasm32 multivalue support and
`wasm-ld`. The test profile also checks Git, GitHub CLI and `ssh-keygen`
for full Python discovery. The default seed profile needs neither Rust
nor Wasm tools. The focused suite checks the wrapper in a checkout and
a linked worktree. Discovery lists skipped tests and their reasons.
Report those alongside the result.

`scripts/dev` sources your optional Bash settings from
`${XDG_CONFIG_HOME:-$HOME/.config}/gilt/dev.sh` before running a command.
Keep local tool paths there. Set `GILT_Z3` and `GILT_TEST_CVC5` to solver
executables, `SPLIT_ROOT` to a non-sibling Split checkout, and `TMPDIR`
and `CARGO_TARGET_DIR` to absolute paths on a writable filesystem.
Export `LD_LIBRARY_PATH` there if Clang needs libraries outside the
system search path. The wrapper puts the release directory ahead of
the inherited `PATH`. When needed it adds a directory with a `z3` link
first so child processes use the configured solver. By default,
temporary files go under the Cargo target directory in `tmp/`.

### Check the production scope before retiring Rust

Run `scripts/dev python3 scripts/retirement_inventory.py` to print the
expectations at `01000adf` as JSON. Full discovery checks the inventory.
The command fails if a required case disappears, a pinned expectation
changes or a new script uses an unclassified Rust dependency.

Look up a command's `dependency` in `dependencies` for the replacement,
acceptance check and status. `open` needs replacement evidence, `retain`
protects existing standalone behavior and `historical` identifies research
replay. `paths` lists current uses and `crates` lists locked dependencies.
`checks` names the required tests by file. Include `ignored` cases during
qualification. A matching inventory establishes scope only. Run the
reference checks separately and require native execution on each listed
host and architecture.

After `scripts/dev cargo build --locked --bin gilt`, run
`scripts/dev python3 -m unittest -v scripts.test_self_host.SelfHost.test_shared_runtime_fault`.
Both compilers build an increment program. The test checks that input 254
produces 255, then checks that returning the input fails on both compilers.
For another comparison, pass named groups of reviewed steps to
`compare_cases(reference, standalone, reviewed)` in
[`check_reference.py`](../scripts/check_reference.py). Keep the expected
output fixed when you change the program.

The comparison also builds a saturating `u64` increment with the C and
direct backends, both with and without `--verify`. Run
`scripts/dev python3 -m unittest -v scripts.test_self_host.SelfHost.test_native_successor_after_emitter_faults`
to check the executables after changing the emitted maximum value.
At `18446744073709551615`, a zero result must trigger the assertion and
exit with status 2. A result one below the maximum passes the assertion.
The comparison must still reject it.

On Linux x86-64, record the verified builds and repeat the comparison with
the same reference binary and standalone stage:

```sh
scripts/dev build ./stage
scripts/dev python3 scripts/check_reference.py ./target/debug/gilt ./stage/gilt-driver --record-gates gates.json
scripts/dev python3 scripts/check_reference.py ./target/debug/gilt ./stage/gilt-driver --replay-gates gates.json
```

Use the path to your Cargo binary if you set a different target directory.
Recording requires a new file. Replay reruns the reviewed cases and compares
the compiler, source, contract and executable hashes, check limits and results
with the record. The reference translation checker simulates all 256 `u8`
inputs for the direct identity build. A separate C build replays the Boolean
identity certificate. The comparison runs both executables and checks each
output against the input, even when the build reports success.

The [reference workflow](../.github/workflows/reference.yml) checks each
frozen Rust test against the Cargo run that must execute it. To inspect
local results, capture both output streams from those three commands in
order and run `scripts/dev python3 scripts/retirement_inventory.py --qualify
default.log recovery.log navigation.log`. The report lists every missing
success by run, file and test name. Shared navigation tests must pass with
and without the editor feature. Check the Cargo exit statuses separately.
The counts cover the 735 required and 244 ignored Rust cases in the freeze.

Six cases under `additional_checks` came
with revision `697981857a3675f7e191db706c247b02b1979aa5`, which allows
pure functions to derive their bodies from exact postconditions. The
default Cargo run must pass all three tests in `tests/executable_contracts.rs`,
including the ignored solver case, and `derived_body_is_not_an_editable_range`
in `tests/preview.rs`. Full discovery must run `test_executable_contracts`
and `test_executable_contract_targets` in `scripts/test_self_host.py`.
A skip for missing Wasm tools leaves coverage incomplete.

Four more cases under `additional_checks` cover Linux x86-64. Full
discovery must pass `test_native_backend_refusals`, `test_native_c_sharedlib`,
`test_native_llvm_sharedlib` and `test_native_llvm_executable` in
`scripts/test_self_host.py`. The LLVM cases require Clang. These results
cover only the tested revision and architecture.

Three more Linux x86-64 cases check multiple inputs, signed argument
limits and tagged matches. Run `test_linux_llvm_scalar_calls`,
`test_linux_c_scalar_calls` and `test_linux_llvm_tagged_matches` in
`scripts/test_self_host.py`. The LLVM cases require Clang.

Run the six `test_linux_arm64_` cases in `scripts/test_self_host.py` with
Clang and `readelf`. They check the executable, project build, object,
shared library and rejected inputs. `test_linux_arm64_instructions`
compares the executable code with `tests/linux_arm64.s`. These cross-build
checks leave native execution and library calls on Linux ARM64 open.

The Windows cross-build checks in `scripts/test_self_host.py` cover target
selection and unsupported combinations in `test_windows_refusals`, console
images in `test_windows_console` and the x86-64 import library and client in
`test_windows_dll`. `test_windows_console_instructions` compares each code
section with the assembly in `tests/windows_console`. The console test
also checks the input limit, constant selector and literal. Install `llvm-readobj`,
Clang, `llvm-objcopy` and `lld-link` to run all four checks.
Native Windows coverage still requires the matching Windows host
and architecture.

Run `test_windows_project` for both Windows project targets and
`test_cross_build_expression_locations` for human and JSON diagnostics.
`test_truncated_link_products` requires Clang, `ld64.lld` and `lld-link`.
It checks that failed links leave new and existing destinations untouched.

The macOS cases in `additional_checks` cover target selection, project
builds, both Mach-O executables and the Apple silicon dylib. Run
`test_macos_targets`, `test_macos_project`, `test_macos_direct_executables`
and `test_macos_llvm_dylib` with Clang, `ld64.lld`, `llvm-nm` and
`llvm-objdump`. Check the signature command on both executables. A
cross-link checks the C consumer's symbols. The flag client also runs
against the scalar LLVM IR compiled for the build host. Native
execution still requires both Mac architectures and the Apple silicon
loader test. Neither target offers a static library.
`test_stage_compacts_long_variable_names` checks that the bootstrap
compiler can still compile a stage whose original source exceeds 64 KiB.

Full discovery must also pass the seventeen CLI version 2 cases listed under
`additional_checks` in `scripts/retirement_inventory.py`. They cover builds,
replay, protected review and publication, contract dependencies,
compatibility proofs, induction, proof scope and incomplete proofs,
exhaustive checks and examples. Six cases check schema 2 snapshots against
reviewed Git sources, including transitive helpers, cycles, constructor
resolution, type layouts, integer aliases and induction predicates.
`test_pinned_file_review` checks that both compilers can read each other's
file snapshots and reject a changed helper under the original snapshot.
`test_named_exhaustive_inputs` checks counts, witnesses and the input limit
for records and enums.
`test_exhaustive_optional_bool_identity` checks all three `Option<bool>`
witnesses and applies the input limit before preconditions.
`test_exhaustive_result_bool_identity` checks each of the four Boolean
`Result` inputs against the same identity contract.
`test_exhaustive_composite_domains` checks mixed payloads, nested types
and counts too large to represent. `test_exhaustive_result_order` checks
all 512 `Result<i8,u8>` witnesses, nested payloads and parameter order.
`test_exhaustive_result_limit` checks 65,536 inputs and refuses 131,072
before applying a precondition.
`test_named_exhaustive_callee_precondition` checks the failing call and
each caller's input when a helper rejects an enum value.
`test_named_modular_contracts` distinguishes a missing helper guarantee
from a helper that violates its guarantee.
`test_named_modular_witnesses` checks the failure code, expression and nested
inputs. `test_named_modular_admission` checks that an impossible precondition
fails with `vacuous-contract`. `test_named_modular_model_must_replay` checks
that a model which satisfies the contract leaves the proof incomplete.
`test_modular_blocked_callers` and `test_scalar_modular_blocked_callers`
check which callers a failed helper blocks and where each diagnostic points.
`test_modular_unverified_dependencies` covers an unknown solver answer,
an insufficient guarantee and a contract that admits no inputs.

To audit the change, compare `01000adf` with `69798185` for the upstream
diff and `e5cf7c51` with `c3367ef4` for the merge. The inventory records
the merged source hashes under `freeze.sources`. At `e5cf7c51` the Rust
test declarations matched the frozen list. The separate Python digest
covers the 372 pre-merge methods by class, name and decorators. Keep these
inputs fixed and account for later tests separately.

Follow [ADR 0006](adr/0006-retire-rust-before-python.md) when changing a
compiler. Keep the original pins. For each change to Rust compiler sources
or the bootstrap compiler and scanner inputs, append a record to the
`rust` or `bootstrap` list in
[`retirement-changes.json`](../scripts/retirement-changes.json):

* Copy `before` and `after` from the inventory diagnostic. The first
  reviewed change after the merge starts at the corresponding
  `freeze.sources` entry's `after` hash. Keep the 17 earlier bootstrap
  records intact. The merge has no maintenance record.
* Set `kind` to `correctness` or `compatibility` and explain the defect
  or compatibility requirement in `need`.
* Only `bootstrap` permits `feature`. Name an open Rust dependency in
  `tool` and explain in `need` why its replacement requires the feature.
* Set `test` to an independent regression such as
  `scripts/test_support.py:test_direct_translation_requires_all_byte_inputs`.
  Run it against the fault and the fix. Reviewers must check that the
  assertion follows from the requirement and covers the stated change.

The inventory checks the source hashes and test declarations. Review the
change itself for undeclared language extensions, indirect tool invocations
and weakened assertions. Keep new tests alongside the frozen cases.

### Verify a change and merge it

All `scripts/dev suite` profiles need Python 3.11 or later. Full discovery
also needs the tools checked by `doctor test`, Rust, Cargo, flock and GNU time
on Linux x86_64. The reference build and retained benchmark evidence
are optional for full discovery. The summary lists each skipped check
and its reason.

At integration, run the affected tests together and run smoke. For
example, after editing the development wrapper and suite profiles:

```sh
scripts/dev python3 -m unittest discover -s scripts -p 'test_*suite*.py' -v
scripts/dev python3 -m unittest -v scripts.test_dev
scripts/dev smoke
```

After the final corrections, commit the changes and run full discovery
before delivery. Use a clean checkout if you want to reuse the result.

```sh
scripts/dev doctor test
scripts/dev suite full
```

This runs the same selection as
`scripts/dev python3 -m unittest discover -s scripts -p 'test_*.py' -v`.
The suite also checks skips against the optional prerequisites. Look for
`tests=passed coverage=passed capture=complete`. Keep the printed run
directory in this worktree. It contains `tests.log` and `summary.json`.
Report skips with their reasons. A capture error leaves the test outcome
visible but prevents reuse.

At merge, check the tree, rerun quick checks and compare the record in
the same worktree. Set `run` to the directory printed by `suite full`.

```sh
git status --short
git rev-parse 'HEAD^{tree}'
scripts/dev python3 -m unittest -v scripts.test_dev.Dev.test_reuse_full_after_merge
scripts/dev smoke
scripts/dev suite full --reuse "$run/summary.json"
```

An empty status and `reuse full` mean the clean tree and recorded inputs
match. Reuse across commits requires an explicit review of every selected
test for revision independence. The current full selection includes release
inventory checks that depend on the revision. Rerun it after a merge that
changes the commit ID, even if the tree matches.

The comparison runs no tests. It trusts the local account and checks
the summary and log against the private completion record in the
worktree's verification directory.
Keep that directory private. Never import another checkout's results.
If the comparison fails, fix the reported mismatch and rerun full
discovery. A focused run or a profile below cannot replace it.

- `scripts/dev suite standalone` checks the Rust-free workflow, bootstrap
  and seven release fixture groups.
- `scripts/dev suite reference` requires `GILT_REFERENCE` or the current
  worktree's debug reference build. Keep the separate Rust checks.
- `scripts/dev suite qualification --archive "$archive" --revision "$revision" --receipt "$receipt" --receipt-sha256 "$pin"`
  checks the identity of the archive and both builds against the pinned
  receipt. It runs synthetic host fixtures without executing the candidate,
  qualifying a host, signing or publishing anything. To compare
  that run, repeat the command with `--reuse "$run/summary.json"` and the
  qualification run directory. The exact revision and artifacts must match.

Keep all required compiler checks, hosted CI, independent host evidence,
redistribution review, promotion and release checks separate.

### Check Rust retirement readiness

Run `scripts/dev suite retirement` to list the blockers for `HEAD` as JSON.
The report includes the frozen production scope and a result for each
requirement. The command exits with status 1 while any requirement remains
failed, missing, stale or incomplete.

The inherited language feature remains unresolved under ADR 0006.
`requirements.freeze` blocks retirement even when every other check
passes. A valid inventory establishes the scope of the change. It grants
no approval or parity credit.

To check local evidence, supply the directory of a full run and the same
trial inputs you used for qualification:

```sh
scripts/dev suite retirement --revision "$revision" \
  --full-summary "$run/summary.json" \
  --archive "$archive" --receipt "$receipt" --receipt-sha256 "$pin"
```

Read `requirements` for the reasons and `artifacts_sha256` for the observed
digests. A different commit makes the full result stale even if the tree
matches. Replacing a compiler at the same path changes its digest.
The command checks local files without running the candidate. Keep running
the reference checks. Local results cannot establish native platform coverage,
hosted reproducibility, a public release or a verified Rust-free replacement.
Those requirements stay missing until their evidence can be verified.

### Check Linux consumer records

Keep the records private. Select the revision and obtain independent SHA-256
digests of the candidate outputs before checking the native runs:

```sh
scripts/dev python3 scripts/retirement_platforms.py "$(git rev-parse HEAD)" pins.json records.json
```

In `pins.json`, map each target to an object of check names and lowercase
SHA-256 digests. Use the check names in
[`LINUX`](../scripts/retirement_platforms.py). Hash the executable or library
that the consumer exercised, or the object file it linked.

In `records.json`, supply a JSON array with one record each for `linux-x86_64`
and `linux-arm64`. Each record has these fields:

* `schema` is `gilt-platform-v1`. `revision` is the full Git commit ID.
* `target`, `builder` and `host` identify the intended target, build machine
  and execution machine by OS and architecture. All three must match.
* `execution` must be `native` and `rust_free` must be `true`. Record the
  actual execution mode even when a translated or emulated run succeeds.
* `checks` maps each check name to `status` and `sha256`. Record `passed`
  only after comparing the consumer result with an independent expectation.
  Record the digest of the bytes the consumer tested.

The command exits with status 1 for missing, stale or inconsistent evidence.
Status 0 confirms that the records match the pins. It cannot authenticate
the builders or prove that the runs occurred. A trial on x86-64 leaves
ARM64 coverage open.

### Prepare a compiler version

Choose the release month when preparing the first alpha. Write
`YYYY.M.0-alpha.1` on one line in `VERSION`. Use a four-digit year and a
month from 1 to 12. Omit leading zeroes. Increase the alpha number for
each new alpha. Remove the suffix for the stable release. Increase the
patch number for each subsequent fix in that month. Start again at patch
zero when preparing a release for a new month.

The optional suffix is `-label.N`. Use lowercase ASCII letters for the
label and a positive integer without leading zeroes for `N`. Copy the
version into the `gilt` package entries in `Cargo.toml` and `Cargo.lock`.
Check all three files and regenerate the standalone guidance before committing:

```sh
scripts/dev python3 scripts/compiler_version.py
scripts/dev python3 scripts/check_trial_capabilities.py --write-guide
scripts/dev python3 scripts/check_trial_capabilities.py
```

The first check prints the compiler version without running Cargo. Standalone
sources need only `VERSION` for this check. If either Cargo file is present,
both must match `VERSION`. Run `scripts/dev python3 scripts/compiler_version.py --reference`
to require both files even when neither is present. The other
commands embed the version and [standalone skill](../skills/gilt-standalone/SKILL.md)
in the driver and check them against the trial inventory. `--write-guide`
also copies the counter, checklist and catalog projects into the installed
starter bundle. Review changes to their contract files separately. The reference
build rejects a mismatch with `Cargo.toml`. Rebuilds use the committed
version regardless of the build date. A release leaves the language
edition, CLI compatibility version and artifact ABI unchanged.

After committing the version, run this separate reference check with Rust:

```sh
scripts/dev python3 scripts/check_reference_version.py
```

It builds `gilt` twice in separate temporary directories with
`SOURCE_DATE_EPOCH` set to dates in different years. Both executables must
print the committed version for `--version`. Each must report edition 1
and legacy file schema 1, accept `--cli-version 2 check` with JSON schema 2,
and emit modules with ABIs `gilt-js-v2` and `gilt-wasm-v1`.

### Parallel worktrees

`GILT_ROOT` names the active checkout. `GILT_MAIN_ROOT` names the primary
checkout, so a linked worktree can find shared tools and the adjacent Split
repository. If you configure a common `CARGO_TARGET_DIR`, each linked
worktree gets a separate `worktrees/<path hash>` directory beneath it for
Cargo builds and artifacts. These directories persist after worktree removal.
Run `scripts/dev` in a checkout to see its paths.

On a host with limited space, set `GILT_BUILD_LOCK` to the same absolute
lock file in every checkout. Its parent must exist and `flock` must be on
`PATH`. The wrapper holds the lock for the command, including `smoke`.
Avoid nesting wrappers that use the same lock.

Define `gilt_preflight` in `dev.sh` to check storage before a command.
It receives the command and arguments after the lock is acquired. A nonzero
exit stops the command. For example:

```bash
GILT_BUILD_LOCK="$HOME/.gilt-build.lock"
gilt_preflight() {
    case "$1" in
        build|test|suite|smoke|compare|cargo|python3) "$HOME/bin/check-build-space" "$CARGO_TARGET_DIR" "$TMPDIR" ;;
    esac
}
```

### Develop the standalone compiler without Rust

On GNU/Linux x86-64, run these commands at the checkout root:

```sh
scripts/dev doctor
scripts/dev smoke
scripts/dev build ./stage
./stage/gilt-driver --help
scripts/dev doctor bootstrap
scripts/dev test
```

`smoke` builds a temporary compiler from the checked-in C seed. It verifies
an identity function against a reviewed contract and checks that the native
program returns 0 and 255 at the two `u8` boundaries. A faulty body must
fail the same contract with `n=255`. Missing Z3 or a failed seed build stops
the check.

`build` keeps the compiler in a new directory. Without an output argument
it uses `$CARGO_TARGET_DIR/stage`, normally `target/stage`. Choose a fresh
directory for each build. `test` runs the full `sh scripts/check-bootstrap.sh`
suite, including the direct backend and Wasm execution.

Check the current seed and scanner tables before editing:

```sh
scripts/dev python3 bootstrap/generate.py --from-c-seed --check
```

This needs Python 3, GCC, binutils and libc development headers. GCC
builds the checked-in C seed. The seed compiles `bootstrap/compiler.gilt`
and the next generation compiles it again. The generator compares their C
output and checks scanner rules and sample programs before writing files.
`--check` reports stale files without changing them.

Edit `bootstrap/compiler.gilt` or the scanner sources in `bootstrap/`.
For example, change `n > 0` to `n >= 1` in the array size check.
Regenerate the seed and scanner tables, review the changed `.in` files,
then rebuild and test:

```sh
scripts/dev python3 bootstrap/generate.py --from-c-seed
scripts/dev test
```

The acceptance tests also need a POSIX shell, GNU coreutils, diffutils,
sed and Z3 for the installed C and direct stages. JavaScript and Wasm
execution need Node.js. Wasm compilation needs Clang with wasm32 and
multivalue support and `wasm-ld`. The tests use temporary directories.
They check a stale byte table, reject a compiler that accepts 65,537
array elements and repeat the checks after restoring the original files.
Run `./stage/gilt-driver rebuild next` to rebuild from the saved stage.
Both `build` and `rebuild` prove the scanner rules before publication.

CI runs this cycle in the `bootstrap` job without Cargo, Rust or a system
copy of gilt. The separate [Rust reference workflow](../.github/workflows/reference.yml)
builds the Rust compiler, runs the comparison tests and checks generation
with `python3 bootstrap/generate.py target/debug/gilt --check`. Invoke it
for every [release and host default promotion](release-policy.md#reference-checks).

### Reference checks and comparisons

For the Rust reference, check Cargo, Rust, Node.js and the PCRE2 header:

```sh
scripts/dev doctor reference
scripts/dev cargo build --locked --bin gilt
scripts/dev python3 -m unittest -v scripts.test_self_host
```

Set `GILT_REQUIRE_WASM=1` to require standalone Wasm execution as CI does.
The comparison tests use the debug compiler in the Cargo target directory.
Set `GILT_REFERENCE` to test a specific reference binary.

Run `scripts/dev compare --stage ./stage/gilt-driver` with the stage you
built above, or set `GILT_STAGE` to an installed `gilt-driver` and run
`scripts/dev compare`. The command forwards arguments to `$SPLIT_ROOT/smoke.py`.
Split checks clean and edited outputs before timing self-hosted gilt, Blood,
Rust and C for three rounds. For a separate run with an existing Rust
reference compiler, use `scripts/dev compare --reference "$GILT_REFERENCE"`.
Split builds neither compiler. Check the compiler path and hash in the
receipt. The checkout revision alone cannot identify the compiler's source.

### Run the release regression fixtures

Run the same checks as the **Release regression fixtures** job on pushes
and pull requests. Use Linux with Python 3.11 or later, Git, OpenSSH
`ssh-keygen` and a GitHub CLI that supports offline attestation checks.

```sh
scripts/dev python3 -m unittest scripts.test_release_fixtures
scripts/dev python3 scripts/release_fixtures.py
```

The first command tests the runner. The second lists the opt-in cases,
then runs packaging, matching source, redistribution, reproducibility,
offline verification, installation and host qualification fixtures.
Expect `OK` and exit status zero. A missing or empty group, a skipped
fixture or a failure makes the command exit with an error.

The fixtures use temporary keys and test data. They need no Rust, installed
gilt, private archives or production credentials. They upload nothing.
Run the C builds, private archive checks and native host tests separately.
A passing run supplies regression evidence only. It leaves the
[promotion requirements](adr/0002-self-hosted-development.md) and
[release controls](adr/0003-release-authorization.md) unchanged.

### Try the standalone Linux compiler

The trial uses the same GNU/Linux x86-64 archive as the production compiler.
Follow the [signed download instructions](../README.md#package-the-linux-compiler) to obtain the
trusted verifier, manifest checker, allowed signers and expected revision.
Keep the previous compiler installed. You can reinstall it in a separate
prefix with its own signed archive and revision, without `--trial`.

Use Python 3.11 or later, OpenSSH `ssh-keygen` with `-Y verify`, glibc
at least as new as the manifest requires and a filesystem that supports
`renameat2` without replacement. Put GCC, binutils, GNU coreutils, sed,
`cmp` and Z3 on a trusted `PATH`. The seed also needs `/bin/sh` and libc
development files. Allow space for the archive, extraction, temporary C
builds and final stage. No Rust toolchain or network access is required.

Set `PREVIOUS` to the absolute path of your current compiler. Use a new
private directory outside your projects, without symlinks in its path.
Stop if any command fails.

```sh
previous=${PREVIOUS:?set the previous compiler path}
"$previous" --version
prefix=$(mktemp -d "$HOME/gilt-trial.XXXXXXXX")
python3 scripts/verify_linux.py "${ARCHIVE:?set the signed archive path}" \
  --allowed-signers ./allowed_signers --revision "${EXPECTED_REVISION:?}" \
  --host x86_64-unknown-linux-gnu --prefix "$prefix" --trial
trial="$prefix/trial-$(basename "$ARCHIVE" .tar.gz)"
"$trial/stage/gilt-driver" --version
"$trial/stage/gilt-driver" --help
"$trial/stage/gilt-driver" skills
"$trial/stage/gilt-driver" build --list-targets
"$trial/stage/gilt-driver" samples "$trial/unions.gilt"
"$previous" samples "$trial/unions.gilt"
```

The installer verifies the archive, builds the C stage, proves the scanner
rules and checks the bundled example before publishing the directory. The
signature covers the archive. Your local tools build the stage. Expect
`examples passed: 1` from the stage and `1 tests passed` from the previous
compiler. Each runs one example. Use `prove` with Z3 for a universal check.

Only the explicit `stage/gilt-driver` path selects the trial. Its sibling
tools must stay together. The top-level `gilt` provides the production
commands and their guidance. The stage prints its own [offline example](trial-capabilities.md#try-the-selected-compiler-offline).
It cannot build static or shared libraries. Web and Wasm execution
need Node.js. Wasm builds also need Clang with wasm32 and multivalue support
and `wasm-ld`. See [how to compare an installed stage](#compare-an-installed-stage).

To roll back, resume using `"$previous"` as in the last command. No project,
shell or active launcher change is necessary. Use copies for edits and new
output directories for builds. Discard only the private trial directory
when finished. `--activate` and `--remove` manage production installations.

Run the Rust-free cycle above separately from the
[pinned comparison](#compare-an-installed-stage) with `STAGE="$trial/stage"`.
A local trial cannot qualify a clean host. Keep the current default until
the required inventory, independent comparisons and Rust-free job pass and
maintainers review external dependencies and rollback. See the
[Linux default decision](linux-default.md).

### Check an installed Linux compiler offline

Use the production GNU/Linux x86-64 package. Check `runtime` in its manifest
for the required libraries and minimum glibc version. The following tools
apply to the single-file examples in this check.

| Operation | Additional prerequisites |
| --- | --- |
| `--version`, `--help`, `skills`, `samples`, run the native example | None |
| `prove`, verified `build` for `web`, `wasm` or `linux-x86_64 --backend direct` | Z3 |
| Verified native `build --backend c` | Z3, GCC, binutils `as` and `ld`, libc development files |
| Verified native `build --backend llvm` | Z3, Clang, `ld`, libc development files |
| Run the JavaScript and Wasm examples | Node.js |
| Build the standalone C seed and check installed stages | POSIX shell, GCC, binutils, libc development files, GNU coreutils, sed, cmp and Z3 |

Copy `scripts/check_linux_offline.py` to a clean host with Python 3.11 or
later and the production tools above on `PATH`. Disconnect the network.
Set `version` to the compiler version in the verified manifest. Pass the
version directory from the installation or extraction:

```sh
python3 check_linux_offline.py "$HOME/gilt versions/gilt-$version-x86_64-unknown-linux-gnu"
```

The script uses temporary homes and tool directories. It runs the packaged
`unions.gilt` sample and checks an identity function against
a fixed contract. A broken implementation must fail at 255. It checks the
requested backends and executable results, then repeats without each of
`z3`, `gcc`, `as`, `ld`, `clang` and `node` on the private path. Missing
Node prevents execution of the modules but leaves both builds available.
One more run gives GCC and Clang an empty sysroot. The C build must report
the missing libc header and the LLVM build must report missing startup
objects and libc at link time. Direct, web and Wasm builds must still run.
The script checks for partial builds and compares earlier output bytes.
It does not disable networking or hide system libraries. A run on a build
machine cannot qualify a clean host.

### Qualify a release host

Copy `release_hosts.py`, `verify_linux.py`, `linux_manifest.py` and both
check scripts in this section from a trusted checkout. Bring the archive,
signed manifest and independently trusted allowed signers file. Set
`ARCHIVE` to the archive path and `REVISION` to the expected full commit ID.
Before disconnecting the clean GNU/Linux x86-64 machine, install OpenSSH
with `ssh-keygen -Y verify` support, Python 3.11 or later, the tools in the
table and Bash, GNU tar, gzip, diffutils and grep. Disconnect and run:

```sh
hosts() {
    python3 release_hosts.py "$ARCHIVE" --allowed-signers ./allowed_signers \
        --revision "$REVISION" --host x86_64-unknown-linux-gnu "$@"
}
hosts --run native --clean > run.json
hosts run.json > matrix.json
```

The first command verifies the archive, installs it under a temporary
prefix and runs the offline and bootstrap checks. The operator confirms
the execution mode and clean environment. Omit `--clean` on a build
machine. Use `--run emulated` or `--run translated` where applicable.

The second command reads a trusted JSON array of dated results. Combine
arrays from trusted runners to retain earlier CI results. For a cross-build
or a missing runner, include a record with `host`, `date` in `YYYY-MM-DD`
format and `mode` set to `cross-built` or `unavailable`. Omit `clean` and
the execution results for these two modes.

Execution records require `host`, `date`, `mode`, `revision`, `archive_sha256`,
`manifest_sha256`, a boolean `clean` and results for `install`, `offline` and
`bootstrap`. Each check records `passed` or `failed`. After a failure, later
checks record `skipped`. A malformed record invalidates the entire matrix.
Keep older runs without a manifest digest separately.

Only a clean native pass for the verified host, revision, archive digest
and signed manifest digest qualifies. Both commands exit with status 1
when the host does not qualify. The publisher signature covers the manifest.
Review the origin of each result separately.

### Qualify the signed Linux trial

Use the same `hosts` function and signed archive. Copy `scripts/trial_stages.py`
beside `release_hosts.py` and `skills/gilt/SKILL.md` to `./SKILL.md` from the
trusted revision. Bring `stages.json` from a [trusted build](trial-comparison.md)
that independently checked the C tools for this candidate. Get `RECEIPT_SHA256`
separately from that job's trusted log. Never calculate it from the supplied
receipt. Use the same C toolchain as the trusted build. On a clean, disconnected
native GNU/Linux x86-64 host with the trial prerequisites and no Rust toolchain, run:

```sh
trial_hosts() {
    hosts --trial --receipt ./stages.json --receipt-sha256 "$RECEIPT_SHA256" "$@"
}
trial_hosts --run native --clean --skills ./SKILL.md > trial.json
trial_hosts trial.json > trial-matrix.json
```

For a rehearsal, omit `--clean`. The runner inherits `PATH` and relies on
the operator to report the host mode and isolation. A rehearsal exits 1
even when all checks pass. Inspect the individual results in `trial.json`.
Use separate arrays for production and trial evidence. Both commands verify
the publisher signature and bind the result to the host, revision, archive
and manifest. Only results with the trusted C stage's `installation_sha256`
can qualify. The signature does not authenticate the runner's report.

Each `kind: trial` record reports these checks in order:

1. `previous` installs and activates the archive's production compiler in
   a temporary private prefix and saves a sample project and contract file.
2. `trial` installs with `--trial`, checks the published driver path and the
   existing installation, and compares each copied input with the signed manifest.
3. `targets` checks the driver's listing for Z3, GCC and direct native builds
   and asks Z3 to solve two known cases. `sample` runs the packaged example
   and checks a direct executable at unsigned 64-bit boundaries. A faulty
   body must produce a confirmed counterexample with `x=4294967296`.
4. `skills` compares the trial directory's top-level `gilt skills` output
   byte for byte with the reviewed file.
5. `rebuild` moves the stage, rebuilds it with the C backend, compares file
   contents and permissions against the installed stage and the trusted C
   inventory, and repeats the sample checks with only Z3 on
   the search path. It then edits the samples help line in `driver.gilt`
   and rebuilds again. Each tool must be distinct and only the `driver`
   binary may change. After the original source is restored, `--help`
   must still show the edited line.
6. `rollback` checks the signed inputs, removes the trial and its stages,
   then runs the active launcher again. The launcher, production files,
   project and archive inputs must remain unchanged.

Keep the trial result separate from the [pinned comparison](#compare-an-installed-stage).
Passing this check does not change the default compiler.

### Compare compiler generations

To check a verified GNU/Linux x86-64 archive without a checkout, copy
`scripts/check-linux-archive.sh` to the host. Install the standalone
prerequisites above plus Bash, GNU tar, gzip, diffutils and grep.
Set `version` to the compiler version in the verified manifest.

```sh
bash check-linux-archive.sh --bootstrap-only "gilt-$version-x86_64-unknown-linux-gnu.tar.gz"
```

The script removes the production compiler from its temporary extraction.
It builds the first stage from the C seed and removes `response.gilt` and
each seed tool in turn. The seed must name each missing tool and leave the
first stage unchanged. The script removes the
extraction and rebuilds with the installed compiler. It compares bytes
and permissions across two C stages and two direct stages. Each stage
regenerates and checks the scanner tables. The script also changes a table
to check that the next rebuild rejects it, then proves the union example
with the relocated C stage.

On GNU/Linux x86-64, use a Linux archive built from the current commit.
For the full comparison, run this command in the checkout with Git and
the prerequisites for both checks on `PATH`:

```sh
bash scripts/check-linux-archive.sh first/*.tar.gz
```

The full comparison runs the offline package check first. It compares
the archive stages with stages built from a clean copy of the bootstrap
inputs at `HEAD`. Both builds exclude Rust, Cargo and system copies of
gilt from the build path. Direct rebuilds also exclude GCC and binutils.
After removing the source copies and earlier stages, the script runs each
relocated compiler against the reviewed transfer contracts. Identical
stages can still share a compiler bug.

### Compare an installed stage

Use the GNU/Linux x86-64 production compiler built at
`3ba8704bca6c9e6160d8b2c20406d68f8b2422aa`. The comparison requires the
SHA-256 digest from the historical build record:
`638931288c89ede46b7f767a7728421ce7565f605b08a93ea67085fbf04b2a52`.
Point `STAGE` at a relocated installation and `GILT_REFERENCE` at the
production binary. Use Python 3.11 or later and a new report path.

```sh
python3 scripts/compare_installed.py "$GILT_REFERENCE" "$STAGE/gilt-driver" \
  --sha256 "$PRODUCTION_SHA256" --out comparison.json
```

For a regression against a local build, add `--current-checkout` and pass
that build's digest. The report sets `reference_kind` to `current_checkout`
and leaves `production_revision` null. The Linux default check rejects it.
For both installed routes, use the [trial comparison runner](trial-comparison.md).

Each comparison runs with its own temporary working directory, home and input
copy. Both inherit the tool search path. The boundary file type-checks, but its
identity function returns zero for 255. Exhaustive checking should exit 1
with that witness. The report keeps the input, arguments, exit codes and
original streams. Each workflow step records the files it writes, environment
and workspace edits in `input`. Replay the steps in order in one fresh
directory, replacing the temporary `HOME` and `TMPDIR` with that directory.
Each compiler must match the reviewed result. Comparison
ignores JSON whitespace and object key order. It preserves array order,
source offsets, paths, evidence fields and stderr.

Exit 1 means at least one comparison failed. Exit 0 covers only the cases
that ran. The inventory tracks commands, individual options, target
combinations and rejections separately. Option entries identify coverage;
some need other arguments to run. Plain commands use human output unless
the entry names another format. Standalone extensions have their own list.
Before a release, review the inventory against `gilt --help`, `gilt help
--json`, `gilt build --list-targets`, the language reference and the
installed `gilt-driver --help`. Review changes to the pinned revision and expected
results independently. Any failing or untested production requirement
blocks a default switch.

Add `--workflows` to check project selection, retry state and output formats.
The comparison runs each command separately against both compilers. It
also checks installed-only behavior such as signed byte enumeration,
invalid arguments and interruption during web startup after a native
build. These checks need GCC and Z3. Set `CC` and `GILT_Z3` to select them.
Run the comparison separately for each relocated installation.

The workflow runs `--version`, `-V` and `skills` with an empty `PATH`.
It checks the installed version against `VERSION` and the guide against
`skills/gilt-standalone/SKILL.md`. The pinned reference reports `0.1.0`
and prints its own guide.

For a single file, `gilt-driver check FILE --edition 1` and
`gilt-driver check FILE --jsonl` check types only. Use
`gilt-driver check FILE --json` for exhaustive verification. The boundary
example passes the type check and fails exhaustive verification at 255.
Run `gilt-driver --cli-version 2 check PATH` for a types-only report that
lists the scope, selected files and skipped checks. Unknown editions and
CLI versions exit 2 and report the supported value. Use `gilt-driver
--cli-version 2 prove PATH` to prove contracts without running examples, or
`gilt-driver exhaustive PATH` to enumerate inputs. Both exit 3 if verification
is incomplete. See the [trial capabilities](trial-capabilities.md) for the
limits on protected verification and builds.

Add `--builds` to include the build matrix. The comparison checks the
published files against the requested targets and runs byte identity on
all 256 inputs. The pinned revision takes JavaScript `BigInt` arguments
for bytes. The installed `gilt-js-v2` module takes `Number` arguments.
For shared byte builds, `pinned_consumer` records the same `BigInt`
caller on both modules. Passing the installed `Number` check alone
leaves promotion blocked.
Web and Wasm require Node. Wasm also needs Clang and `wasm-ld`. Git
provides the parent revision for protected project checks.

Set `GILT_PREVIOUS_COMPILER` to the previous installation's `compiler`
executable for `bootstrap STAGE OUTPUT`. Each bootstrap and rebuild
comparison builds two generations, compares their files and checks a
byte identity after relocation. `--require shell_retirement` rejects
an installed stage with a `gilt` entry, even a dangling symlink. Pass
the stage's `gilt-driver`. Without `--builds`, these comparisons and
the build matrix stay untested and block shell retirement.

To run the workflows for a decision, add `--require shell_retirement`
or `--require default_promotion` to the comparison command. Exit 1 means
that a required case failed or remains untested. `blocking` lists those
cases for both decisions. Shell retirement uses `inventory`, which checks
each compiler against its own reviewed behavior. It covers the shared
commands and standalone workflows. `promotion` checks shared results
against the pinned production commands, targets and rejections. A row can
pass retirement and still be `incompatible`. Look in `reviewed_tests`
under `differences` for the zero-based step and fields that differ.
For example, the installed modular proof can reject a weak callee with
exit 2 where production returns 1. Neither check establishes that a stage
runs without Rust or the old driver. Check that separately on relocated
C and direct installations.

`reviewed_tests` links each measured entry to its exact comparison and
ticket. For a gap, look up its group and entry in `follow_up`, then use
the fixture and expected observations in `checks`. For example,
`test [PATH] --exact ID --show-output --jsonl` needs the selected test's
ID, its output and the final stream summary. Running without `--show-output`
leaves this entry open. The boundary comparison also leaves the repair,
arithmetic errors and project file selection untested. In a project,
`check --json FILE` checks types and `check FILE --json` checks every
input in a supported finite domain.
Review the inventory and the separate coverage list in
`scripts/installed_coverage.py` together whenever the command set changes.
The comparison rejects entries missing from either list and disagreements
about which production cases block shell retirement.

### Check scalar support before publication

On Linux x86-64, run the current production compiler and a relocated stage
against the same fixtures. Keep the pinned comparison above for release
parity. Use a new report path.

```sh
scripts/dev python3 scripts/check_support.py "$GILT" "$STAGE/gilt-driver" --out support.json
```

The JSON report records each command, compiler, dialect, type, target and ABI.
Exit 1 blocks publication. Check rows with `matches: false` for missing tools,
unexpected diagnostics, changed target listings or failed artifact checks.
For installed `all` builds, `missing_production_targets` lists targets that
only the production group selects. `matches` checks the advertised group.
A nonempty list leaves target parity open even when that check passes.
Add a public invocation and its expected result for each new route. Update
the ABI check and the rejection cases before advertising support.

| Compiler | Dialect and command | Target and ABI | Checked behavior |
| --- | --- | --- | --- |
| Both | Pure `check --edition 1` | Source | A faulty byte identity type-checks. |
| Both | Pure `check` | Source | Exhaustive checking finds the failure at 255. |
| Both | Pure `prove` | Source | Boolean and integer identities at all eight widths, the guarded `f32` and `f64` thresholds and string scalar counts pass. Both reject a comparison of string contents at `result == x`. |
| Production | Pure `obligation` | Boolean split certificate | Replay succeeds for `bool` and rejects `u16`. |
| Installed | Pure `build --require-replay` | Boolean split certificate | Replay a production certificate for `bool`. Require the replay checker to reject `u8` without changing the prior release. |
| Both | Pure `build` and imperative `runtime` | Native C host triple or direct `x86_64-linux` | Run the byte identity at 0 and 255 or check the runtime program prints 73. |
| Production | Pure `build --backend c` | Native executable and Linux x86-64 `x86_64-linux-sysv-gilt-c-v1` shared library | Run every signed and unsigned integer identity at both endpoints. |
| Both | Pure `build --target all` | Each selected target's ABI | The installed group covers native, web and Wasm. Only production includes Linux ARM64, macOS and Windows cross-builds. Both select only native for static libraries. |
| Both | `runtime --emit module` | `gilt-js-v2` and `gilt-wasm-v1` | Call each byte identity at 0 and 255. |
| Production | `runtime --emit sharedlib` | `x86_64-linux-sysv-gilt-v2` | Call the byte identity at 0 and 255. The installed stage rejects this command. |
| Production | Pure `build` | Native LLVM host triple and Linux x86-64 alias | Run the byte identity at both endpoints. Run `u16` at 0 and 65535 on LLVM, direct and Wasm. |
| Both | Pure `build` | Production `es-module` and `wasm`, installed `gilt-js-v2` and `gilt-wasm-v1` | Call byte exports with `Number` in JavaScript and `i32` in Wasm. Check rejection of the wrong carrier. Production JavaScript also checks both endpoints of every other integer type. |
| Both | Pure `build --emit object` | Native direct `x86_64-linux-sysv-gilt-v1` | Compile a client against the header and check all 256 bytes. |
| Production | Pure `build --backend llvm --emit sharedlib` | Native `x86_64-linux-sysv-gilt-v1` | Check `None` and all 256 `Some` byte payloads through the published header. |
| Production | Pure `build` | Linux x86-64 and arm64 libraries and objects, Windows x86-64 and macOS arm64 shared libraries | Check the published file and declared gilt v1 ABI. |
| Production | Pure `build` | Linux arm64, macOS and Windows arm64 and x86-64 executables | Check the file and platform ABI without running foreign binaries. |

The installed driver omits the ABI field for pure native C executables.
The check reads the ELF header and runs the executable on the host.

The check requests translation validation for the production direct byte
executable across all 256 inputs. It records source proof, execution,
certificate replay and translation validation separately. A startup check
alone leaves execution at `not-run`.

Each listed unsupported target and output pair must fail. Production also
rejects joint native and web `u16` exports and a request for direct `u16`
translation validation. It also rejects
a joint web and Wasm build where only Wasm forbids
the precondition. Both compilers must refuse an occupied destination.
The check compares file contents, modes and directory entries after each
rejection, including the previous release and any staging files.

## Optional profiling

Use [compiler profiles](profiling.md#profile-a-command) for stage timings.
On Linux, `scripts/dev` also looks for `perf`, `valgrind` and `heaptrack`.
Use an optimized binary with debug symbols for stack traces. Keep profiling
runs separate from timing samples. A profiler can change both time and memory.
Check the host's performance counter policy before using `perf`.

For package energy, follow [Split's measurement instructions](https://github.com/razzeee/language-benchmarks#reproduce-a-run).
An administrator must authorize access on hosts with restricted counters.
Leave energy collection disabled if access is unavailable.

## Bounded search schedules

```sh
scripts/dev cargo test --locked --test web_records pair_ -- --ignored
```

The test checks 96 schedules. Two children each send one source ID through
a native channel with one slot. Either child can send first. The parent
receives before or after the second send, then drains the channel. The
second sender waits if the slot is full. The test reuses these four channel
recordings across four success and failure combinations. The controller
can cancel at any of the five boundaries around the four operations or
skip cancellation. Cancellation stops publication while the channel drains.

Each schedule records `1` and `2` for sends, `r` for receive and `c` for
cancellation. The explorer allows five steps per schedule, 16 pending
prefixes and 96 schedules. A native trace that fills its 32 events is
incomplete. The test compares channel events and controller decisions
with a separate model and replays a controller that publishes on the first
success. This covers scripted replies only. It makes no claim about browser
timing or parallel workers.

## Browser form events

Build a standalone compiler with `scripts/dev build stage` or set `GILT_DRIVER`
to the absolute path of an existing stage's `gilt-driver`. With Z3 on `PATH`,
`playwright-core` available to Node and its Chromium installed, run:

```sh
scripts/gilt-web build examples/transfer.gilt --baseline examples/transfer.contracts.json \
  --target web --view tests/form-events.gilt --out app
node tests/form-events.cjs app/program.mjs
```

The browser test checks keyboard submission, focus, default actions and
handler lifetime across failed mounts, remounts and disposal.

## Check the installed checklist and catalog

Run both starters on Linux x86-64 and in Chromium. Use an installed
standalone compiler built from the same revision as the examples. The
commands below use the stage built above.

Install Z3, GCC, pkg-config and development files for GTK 4.14 or later,
libcurl 7.68 or later and JSON-GLib 1.10 or later. The desktop check needs
GNOME Shell 51, Bubblewrap with user namespaces, D-Bus, `gsettings` and
system Python 3 with PyGObject and AT-SPI 2. It starts a private Wayland
session with its own home, clipboard and network. The browser check needs
Node.js 22 or later, `playwright-core` on the Node module path and a
compatible Chromium executable. Leave loopback port 18882 free.

```sh
export CHROMIUM="$(command -v chromium)"
driver="$PWD/stage/gilt-driver"
python3 tests/applications/verify.py "$driver"
```

Look for `Both hosts passed the shared scenarios.` The runner exits with
an error if either host fails or lacks a prerequisite. A single host
cannot establish parity. The first line names a private directory under
`TMPDIR`. Keep the JSON reports, `native/check.log`, `web/check.log` and
the PNGs in each host directory together. Inspect `complete.png` and
`published.png` for keyboard focus and the publication notice. Check
`local.png`, `loading.png` and `error.png` for wrapping, literal title
text and the previous query. The windows are 320 logical pixels wide
with enlarged text and reduced motion. The Chromium viewport is 320 pixels
wide and 940 pixels high.
The checks observe AT-SPI announcements and Chromium's live regions.
They do not record speech.

The runner compares the installed starters with the checked-in sources
and contracts before building them unchanged. A third build adds only
the documented `service` setting to a copy of the catalog. Both hosts
run the same [actions and expectations](../tests/applications/scenario.py).
Each should send 20 requests. Two pairs test replacement, one request
tests Cancel, 13 cover failure and retry, and two cover closing during
a search and reopening. The loopback server checks for a disconnect
before it attempts a late reply. The timeout uses the real five-second
deadline. For a separate late success, the runner advances the browser
clock and wraps `clock_gettime` at link time in the live test executable.
Both hosts must reject the reply before their timers fire.
The browser also submits a GET form with scripts disabled.
Direct HTTP checks cover escaping and isolation between visitors.

Read `source_proof` separately from the interaction logs. The live
build's `search_proof` covers the source decisions to issue work and
accept completions under the reviewed search contract. The runner asks
the installed compiler to reject a transition that accepts a canceled
ticket and a separate change that weakens its contract. It also runs
the search histories for duplicate replies and the maximum epoch.
These executions sample compiler output, rendering, storage, transport
and scheduling. The source proofs do not cover those systems.

For browser startup, history, stale assets and a controlled clock, run
these additional checks with the same compiler:

```sh
node tests/application-resume.cjs "$driver"
node tests/application-retry.cjs "$driver"
```

## Local tickets

The project tracker is `.scratch/<feature>/`. Save the specification as
`spec.md` and numbered tickets under `issues/`. Use `ready-for-agent` for
new tickets. Keep experiments and reports in `.scratch/experiments/` and
`.scratch/reports/`. Git ignores these local files.

Run `scripts/dev python3 scripts/tickets.py native-builds` to validate tickets
and list available work. Add `--dot` to generate a Graphviz graph from the
same files. Arrows point from each blocker to the work it enables.

When resuming a spec, use `--status` to see what remains:

```sh
scripts/dev python3 scripts/tickets.py standalone-release --status
```

The report counts tickets by state and lists each unfinished ticket
with its unfinished direct dependencies. A `ready-for-agent` ticket
appears as `waiting` until all its dependencies are done. If the report
shows zero ready tickets, check the list. An empty list means all tickets
are done. Blocked work still gives a successful exit status.

On a `blocked` or `in-progress` ticket, you can explain what remains
with one line such as `**Reason:** The build needs an independent host.`
Remove the field when the ticket becomes ready or done. The report
shows only explicit reasons. Use `--status` or `--dot` separately.

For new specs, give each requirement a stable ID on its own line in
`spec.md`. Keep the ID when editing or reordering requirements.

```markdown
- [REQ-host] An omitted target selects the host.
- [REQ-alias] Selecting the same platform twice produces one artifact.
```

Add a line such as `**Requirements:** REQ-host, REQ-alias` to each ticket.
Several tickets can cover the same requirement. Before implementation run
`scripts/dev python3 scripts/tickets.py FEATURE --check-coverage`.
The check rejects missing, duplicate or unreferenced declarations and
unknown ticket references. You can combine `--check-coverage` with `--status`.
The normal command checks coverage automatically when IDs are present.
Older specs without IDs still support dependency checks. Reviewers check
whether the acceptance criteria actually cover the referenced requirements.

Use one numbered Markdown file per ticket. Start `01-build.md` with
`# 01: Build`. Include `**What to build:**`, `**Blocked by:**` and
`**Status:**` fields and a checklist of acceptance criteria. Separate blockers
with semicolons, as in `01: Build; 02: Run`, or write `None`.
Use `ready-for-agent`, `in-progress`, `blocked` or `done`. Only ready tickets
whose blockers are all done appear in the work list. Check every acceptance
item before marking a ticket `done`.
