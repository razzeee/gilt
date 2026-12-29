# Compare both installed trial stages

Use a trusted checkout at the full candidate commit on GNU/Linux x86-64.
Keep the tracked tree clean and put all job outputs outside the checkout.
Both commands check the contents and executable bits of the tracked scripts
and bootstrap files. Remove untracked files and packages under `scripts/`,
including ignored ones. The runners bypass `__pycache__`. Use Python's
`-I -S` flags to keep local modules off the import path during startup.
Keep the reference, previous compiler and candidate in separate private
directories. See the [comparison prerequisites](development.md#compare-an-installed-stage).

## Reproduce the production reference

The historical Split `policy.json` has SHA-256
`0bae8b980d5c7894b416c4cfe4a8e1f49db9f1218ee208c3a9f057e1cb02c47a`.
Its `gilt_build` records the revision, a clean tracked tree and the binary
digest below. The December 29, 2026 `build.json` records a frozen rebuild
that matched this digest twice. The policy and lockfile hashes stayed
unchanged. Keep the historical pin even if a local build differs.

The rebuild used Fedora 45, glibc 2.44, Git 2.56.1, rustc 1.100.1
`20ddd0171`, Cargo 1.100.1 `3acc79c0c`, GCC 16.2.1 and GNU ld
2.47.20260726. Start with the locked dependencies cached locally.

```sh
set -eu
production=3ba8704bca6c9e6160d8b2c20406d68f8b2422aa
PRODUCTION_SHA256=638931288c89ede46b7f767a7728421ce7565f605b08a93ea67085fbf04b2a52
work=$(realpath "$(mktemp -d)")
GILT_REFERENCE="$work/target/release/gilt"
(
  export GIT_NO_REPLACE_OBJECTS=1 GIT_NO_LAZY_FETCH=1
  export CARGO_TARGET_DIR="$work/target" CARGO_NET_OFFLINE=true RUSTUP_AUTO_INSTALL=0
  test "$(git rev-parse "$production^{tree}")" = 966fdeefb8fcf7a1e6795673fa4909e8c5895c74
  git archive --format=tar --output="$work/source.tar" "$production"
  cd "$work"
  echo '4ac6a35c6ca6ced5f259cbae9128cc7ac4751f8288e1611515210c03486c224d  source.tar' | sha256sum -c -
  mkdir source
  tar -xf source.tar -C source
  cd source
  echo 'a685b0ce14c6cf226a098bb6f71934ca1842f1acbfd7999fec737663b56e1cc4  Cargo.lock' | sha256sum -c -
  systemd-run --user --scope -p MemoryMax=1100M -p MemorySwapMax=0 \
    -p CPUWeight=10 -p IOWeight=10 cargo build --frozen --release --bin gilt -j1
)
printf '%s  %s\n' "$PRODUCTION_SHA256" "$GILT_REFERENCE" | sha256sum -c -
```

## Obtain the previous compiler

Get the `compiler` executable and `previous-build.json` from a trusted
earlier standalone build. The record must contain the full source commit
in `revision` and the executable's SHA-256 in `compiler_sha256`. Retrieve
`PREVIOUS_BUILD_SHA256` separately from the trusted build log. Never
generate a record or its expected digest from files supplied for comparison.

To produce a new record in the trusted build job, bootstrap the
[earlier launcher](profiling.md) with GCC, GNU sed and Z3:

```sh
old=$(realpath "$(mktemp -d)")
previous_revision=303637f9461ef58a5c6e517e680450760c2fa7e4
git --no-replace-objects archive --output="$old/source.tar" "$previous_revision"
tar -xf "$old/source.tar" -C "$old"
(cd "$old" && bootstrap/gilt bootstrap stage)
export GILT_PREVIOUS_COMPILER="$old/stage/compiler"
test -x "$GILT_PREVIOUS_COMPILER"
PREVIOUS_BUILD="$old/previous-build.json"
printf '{"revision":"%s","compiler_sha256":"%s"}\n' \
  "$previous_revision" "$(sha256sum < "$GILT_PREVIOUS_COMPILER" | cut -d' ' -f1)" \
  > "$PREVIOUS_BUILD"
sha256sum "$PREVIOUS_BUILD"
```

## Construct and attest the stages

In the trusted build job, set `ARCHIVE` to the release `.tar.gz` with
adjacent `.json` and `.json.sig` files. Obtain `ALLOWED_SIGNERS` and the
full `REVISION` independently from the publisher. Use a new `JOB` directory.

```sh
python3 -I -S scripts/trial_stages.py "$ARCHIVE" --revision "$REVISION" \
  --allowed-signers "$ALLOWED_SIGNERS" --out "$JOB"
sha256sum "$JOB/stages.json"
```

The job copies the inputs, then runs `verify_linux.py` with `--host
x86_64-unknown-linux-gnu --prefix "$JOB/prefix" --trial`. It checks the
manifest signature for identity `gilt` and namespace `gilt-release`, the
revision, host and archive digest, then installs and bootstraps the trial.
The installed `stage/gilt-driver` runs `rebuild build-c --backend c` and
`rebuild build-direct --backend direct`. The job moves the results to
`$JOB/c` and `$JOB/direct` before recording their identities.

The receipt binds the working directory and command arguments to the
archive, manifest, signature and allowed signers by SHA-256. Each route
records the absolute driver path, the build manifest's `stage_sha256`
and a separate `installation_sha256` over the directory mode and every
file's name, type, mode and content digest. Stages must be flat and contain
only regular files. Links and a sibling `gilt` fail the check.

## Run the comparison

Keep the job directory private and in place. Use the same checkout and
Python interpreter. Retrieve `RECEIPT_SHA256` from the trusted job log
through an independent channel. Never derive it from a supplied receipt
or the installations under test. Set `PREVIOUS_BUILD` to the earlier build
record and export `GILT_PREVIOUS_COMPILER` with the executable's absolute
path. Choose a new `REPORTS` directory.

```sh
python3 -I -S scripts/trial_comparison.py "$ARCHIVE" --revision "$REVISION" \
  --reference "$GILT_REFERENCE" --sha256 "$PRODUCTION_SHA256" \
  --previous-build "$PREVIOUS_BUILD" --previous-build-sha256 "$PREVIOUS_BUILD_SHA256" \
  --receipt "$JOB/stages.json" --receipt-sha256 "$RECEIPT_SHA256" --out "$REPORTS"
```

The runner verifies the signature again and checks the pin, previous compiler,
candidate and stages before creating the output directory. It repeats the
digest checks after each comparison. It runs `--require shell_retirement
--builds` on both routes. Keep `c.json`, `direct.json` and `comparisons.json`
together. The last file binds the two report digests to the candidate,
reference, previous build record, previous executable and receipt.
It lists `shell_retirement` and `default_promotion`
blockers separately.

Exit 0 means both shell retirement checks passed. Exit 1 means at least
one still has gaps. Exit 2 means the inputs or reports failed validation.
Keep partial reports for diagnosis. The summary cannot replace the
[release job record](linux-default.md#inspect-local-evidence), establish
clean-host status or approve a switch.
