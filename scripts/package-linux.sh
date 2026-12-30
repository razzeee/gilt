#!/usr/bin/env bash
set -euo pipefail
export LC_ALL=C TZ=UTC SOURCE_DATE_EPOCH=0
umask 022

output=$(realpath -m "${1:?pass a new output directory}")
cd "$(dirname "$0")/.."
git diff --quiet HEAD -- || { echo "Package a clean revision" >&2; exit 1; }
revision=$(git rev-parse HEAD)
source_dir=$PWD
version=$(python3 scripts/compiler_version.py --reference)
host=$(rustc -vV | awk '/^host:/ {print $2}')
case "$host" in
    *-linux-gnu) ;;
    *) echo "Expected a GNU/Linux host, got $host" >&2; exit 1 ;;
esac
if [[ -e "$output" ]]; then
    echo "Output already exists: $output" >&2
    exit 1
fi

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
export CARGO_TARGET_DIR="$work/target"
export CARGO_ENCODED_RUSTFLAGS="--remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}=/cargo"$'\x1f'"--remap-path-prefix=$PWD=/gilt"$'\x1f'"--remap-path-prefix=$work=/build"
cargo build --locked --release --bin gilt --target "$host"
binary="$CARGO_TARGET_DIR/$host/release/gilt"
name="gilt-$version-$host"
mkdir "$work/$name"
install -m755 "$binary" "$work/$name/gilt"
install -m644 examples/unions.gilt "$work/$name/"
mkdir "$work/$name/bootstrap"
chmod 00755 "$work/$name/bootstrap"
install -m755 bootstrap/gilt "$work/$name/bootstrap/"
install -m644 bootstrap/{compiler,scan,rules,tables,pure,named,project,operator,precedence,punctuation}.gilt \
    bootstrap/{lexer,identifier}.gilt bootstrap/{compiler,scan,byte_classes,operator_pairs,precedence}.in \
    bootstrap/{baseline,samples,elf,integer,lower,response,report,projects,imperative,preview,editor,rebuild,modular,driver}.gilt bootstrap/driver.c \
    bootstrap/{application-native.mjs,application-runtime.mjs,application-starters.json,application-web.mjs,application.mjs,docs.mjs,package.mjs,release.mjs,scalar.h,scalar.mjs,scalar.smt2} src/{runtime,native_io}.c src/native_strings.{h,c} src/web/json.js \
    src/runtime/http.c "$work/$name/bootstrap/"
python3 scripts/linux_notices.py write "$work/$name"
chmod 644 "$work/$name/LICENSE" "$work/$name/licenses.txt" "$work/$name/COPYRIGHT-library.html"
cd "$work"
tar --format=ustar --sort=name --owner=0 --group=0 --numeric-owner --mtime=@0 \
    -cf - "$name/gilt" "$name/unions.gilt" "$name/bootstrap" "$name/licenses.txt" \
    "$name/LICENSE" "$name/COPYRIGHT-library.html" | gzip -n > "$name.tar.gz"
sha256sum "$name.tar.gz" > "$name.tar.gz.sha256"
cd "$source_dir"
git diff --quiet HEAD -- && [[ $(git rev-parse HEAD) == "$revision" ]] || {
    echo "Source changed during packaging" >&2
    exit 1
}
python3 scripts/linux_manifest.py write "$work/$name.tar.gz" "$work/$name"
mkdir "$output"
mv "$work/$name.tar.gz" "$work/$name.tar.gz.sha256" "$work/$name.tar.gz.json" "$output/"
