# Rebuild a private gilt trial offline

On GNU/Linux x86-64, install Python 3.12 or later, a POSIX shell, GNU
coreutils, sed, diffutils, GCC with glibc development files, binutils and
Z3 before disconnecting. Use the tool versions in the binary manifest.
Put `z3` on `PATH` or set `GILT_Z3` to its absolute path.

The C build uses the included compiler seed, gilt sources and C runtime
under `LICENSE`. It has no package manager dependencies. `trial.json`
locks the input hashes, tool versions and binary archive digest. The
Rust reference and its Cargo dependencies play no part in this build.

In a clean checkout of the trial commit, keep the private
binary and its `.json` file together. Set `trial` to the absolute path
of the binary archive and `work` to a private directory outside the
checkout. First compare the binary and manifest with a fresh C build.
Then create the source archive and test the checkout:

```sh
python3 scripts/package_trial.py check "$(dirname "$trial")"
python3 scripts/trial_source.py "$trial" "$work/source.tar.gz"
python3 scripts/rebuild_trial.py "$trial"
```

Use only trusted archives. Compare the source archive checksum with an
independently obtained value before running any included code. Unpack
it in a fresh directory with GNU tar and gzip:

```sh
mkdir "$work/unpacked"
tar -xzf "$work/source.tar.gz" -C "$work/unpacked"
cd "$work"/unpacked/gilt-*-source
python3 scripts/rebuild_trial.py "$trial"
```

The offline check needs the same binary archive and its `.json` file.
It checks the archive inventory, permissions, examples and version.
It uses `readelf` to compare linked libraries and glibc requirements
with the manifest and checks the local GCC, assembler, linker and Z3 versions.
It builds the C seed, then two successive C and two successive direct
stages. It compares files and permissions within each route and checks
the C output against the trial. Each stage must reproduce the scanner
tables. The check moves all four stages and removes the seed build.
Each relocated compiler runs seven transfer examples and completes 15
solver checks against `examples/transfer.contracts.json`. A faulty debit
must fail the permitted transfer example and produce a counterexample
against the same contracts.
These checks cover one host.
