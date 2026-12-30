# Stage the source for a Linux compiler

Distribution remains blocked pending human review. This procedure prepares
a local candidate for Corresponding Source under GPL-3.0-only. It covers the
default `gilt` binary for `x86_64-unknown-linux-gnu`, including the embedded
runtime. It grants no exception for the runtime and records no approval.

## Match the package

Start at the root of a clean checkout of the manifest revision. Use the
packaging host's Rust and Cargo versions, Rust library copyright file,
Python 3.11 or newer, Git and GNU `readelf`. The local Cargo cache must already contain
the registry index and every crate in `Cargo.lock`, including optional
and other platform dependencies. Missing inputs stop staging. Use a
trusted checkout and cache, with the network disabled.

Keep the archive, its adjacent `.tar.gz.json` manifest and the new source
directory outside the checkout. For example:

```sh
version=$(python3 scripts/compiler_version.py --reference)
archive=../package/gilt-$version-x86_64-unknown-linux-gnu.tar.gz
source_dir=../gilt-source
python3 scripts/stage_source.py "$archive" "$source_dir"
python3 scripts/stage_source.py --check "$archive" "$source_dir"
sha256sum "$archive" "$archive.json" "$source_dir/SOURCE.json"
```

Compare both package hashes with trusted release records and `SOURCE.json`.
Verify the signed manifest separately with `scripts/verify_linux.py` before
trusting a release. Staging checks the full manifest, including command
prerequisites, shared libraries and the minimum glibc version. It reads the
ELF headers without running the packaged compiler. Matching input hashes
alone cannot prove which sources produced a binary.

`--check` repeats staging in a temporary directory. It compares paths, modes
and file hashes, including the report, without trusting the staged file list.
Review the compiler and bootstrap list against `git ls-files src bootstrap`
and `scripts/compiler-sources.txt`. Review the other inputs against
`scripts/package-linux.sh`, `build.rs` and `scripts/verify_linux.py`. The
stage includes the generated scanner inputs and their generators, runtime
headers, bundled skill, packaged example, license and notices. It omits the
optional editor parser, repository test suite and unrelated project files.

Cargo vendors the locked registry sources offline into `crates/`. The
stager compares their names, versions and package checksums with `Cargo.lock`,
checks file hashes and reconciles the host grants with `licenses.txt`. It
removes crate VCS metadata and its file checksum. Inspect the remaining
files for private data and verify the preferred sources for generated code.
Review every dependency's terms, including crates outside the host build.
An empty `grants` list means there was no top-level LICENSE or COPYING file.
For example, inspect `r-efi`'s README and AUTHORS and resolve any missing
license texts before distributing those sources.

## Rebuild offline

Use the same installed toolchain, linker and GNU/Linux development libraries
as the packager. Run `--check` first or verify `SOURCE.json` against a
trusted digest. The rebuild runs build scripts from the stage. A report
supplied with untrusted sources cannot authenticate them.

From the checkout, with the network disabled:

```sh
python3 scripts/stage_source.py --rebuild "$archive" "$source_dir"
```

The command checks the archive against its manifest and the staged files
against `SOURCE.json`. It runs Cargo in the stage with `--locked --offline`,
an empty Cargo home and a fresh target directory. It maps `crates/` to the
registry prefix recorded at staging so panic locations match the packaged
build. The rebuild needs no registry cache.

The command fails if the rebuilt compiler's SHA-256 differs from
`entries.gilt.sha256` in the package manifest. On a match it checks the
rebuilt compiler's version, runs the packaged example and prints the digest.
Investigate any difference before release.

## Resolve the remaining obligations

`COPYRIGHT-library.html` contains notices. Cargo does not vendor the Rust
standard library, compiler builtins or toolchain. Record `rustc -vV`, the
target and any distributor patches. Identify linked Rust code and obtain
the matching preferred source, dependencies, patches and build scripts
for any covered components. Check whether the installed `rust-src` set
is complete for that build. Review the toolchain's general-purpose tool
status and each System Library exclusion separately. Check whether a User
Product requires Installation Information. Resolve outstanding grants,
compatibility and source gaps with the reviewer. Keep the existing package
notice and release checks in force.

Only after explicit approval, provide the reviewed source, any required
supplements and rebuild instructions alongside the binary under GPLv3
section 6(d). Put a clear source download link beside the matching binary,
with equivalent access at no extra charge. Identify the revision and hashes,
test the download and offline rebuild, and keep source available for as
long as the binary is offered. The staging command uploads nothing.
