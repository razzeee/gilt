# Stage the source for a Linux compiler

Distribution remains blocked pending human review. This procedure prepares
a local candidate for Corresponding Source under GPL-3.0-only. It covers the
default `gilt` binary for `x86_64-unknown-linux-gnu`, including the embedded
runtime. It grants no exception for the runtime and records no approval.

## Match the package

Start at the root of a clean checkout of the manifest revision. Use the
packaging host's Rust and Cargo versions, Rust library copyright file,
Python 3.11 or newer and Git. The local Cargo cache must already contain
the registry index and every crate in `Cargo.lock`, including optional
and other platform dependencies. Missing inputs stop staging. Use a
trusted checkout and cache, with the network disabled.

Keep the archive, its adjacent `.tar.gz.json` manifest and the new source
directory outside the checkout. For example:

```sh
archive=../package/gilt-0.1.0-x86_64-unknown-linux-gnu.tar.gz
source_dir=../gilt-source
python3 scripts/stage_source.py "$archive" "$source_dir"
python3 scripts/stage_source.py --check "$archive" "$source_dir"
sha256sum "$archive" "$archive.json" "$source_dir/SOURCE.json"
```

Compare both package hashes with trusted release records and `SOURCE.json`.
Verify the signed manifest separately with `scripts/verify_linux.py` before
trusting a release. Staging never executes the packaged compiler. Matching
hashes identify the inputs but cannot prove which sources produced a binary.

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
as the packager. Start in the staged directory so Cargo finds its relative
source replacement in `.cargo/config.toml`. Use a fresh build directory
outside the stage and an empty Cargo home. In Bash:

```bash
set -euo pipefail
work=$(mktemp -d)
export LC_ALL=C TZ=UTC SOURCE_DATE_EPOCH=0 CARGO_NET_OFFLINE=true
export CARGO_HOME="$work/cargo" CARGO_TARGET_DIR="$work/target"
export CARGO_ENCODED_RUSTFLAGS="--remap-path-prefix=$PWD=/gilt"$'\x1f'"--remap-path-prefix=$work=/build"
host=x86_64-unknown-linux-gnu
cargo build --locked --offline --release --bin gilt --target "$host"
binary="$CARGO_TARGET_DIR/$host/release/gilt"
"$binary" --version
"$binary" samples examples/unions.gilt
sha256sum "$binary"
```

Compare the result with `entries.gilt.sha256` in the original manifest.
Investigate differences before release. Vendored crate paths can differ
from the original registry paths in panic locations. A successful build
and sample alone do not establish byte identity. The packaging script
requires the original Git checkout to record the revision and notices.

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
