#!/usr/bin/env bash
set -euo pipefail
export LC_ALL=C TZ=UTC SOURCE_DATE_EPOCH=0
umask 022

output=$(realpath -m "${1:?pass a new output directory}")
cd "$(dirname "$0")/.."
git diff --quiet HEAD -- || { echo "Package a clean revision" >&2; exit 1; }
revision=$(git rev-parse HEAD)
source_dir=$PWD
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
version=$("$binary" --version)
name="gilt-${version#gilt }-$host"
mkdir "$work/$name"
install -m755 "$binary" "$work/$name/gilt"
install -m644 examples/unions.gilt "$work/$name/"
install -m644 "$(rustc --print sysroot)/share/doc/rust/COPYRIGHT-library.html" "$work/$name/"
cargo metadata --locked --format-version 1 --filter-platform "$host" |
    python3 -c '
import json, sys
from pathlib import Path

for package in sorted(json.load(sys.stdin)["packages"], key=lambda p: (p["name"], p["version"])):
    print(package["name"], package["version"], package["license"])
    if package["source"] is None:
        continue
    directory = Path(package["manifest_path"]).parent
    notices = sorted(f for f in directory.iterdir()
                     if f.name.upper().startswith(("LICENSE", "COPYING", "NOTICE")))
    if not notices:
        sys.exit("Missing license for " + package["name"])
    for notice in notices:
        print(notice.name)
        print(notice.read_text(encoding="utf-8"))
' > "$work/$name/licenses.txt"
mkdir "$work/$name/bootstrap"
install -m755 bootstrap/gilt "$work/$name/bootstrap/"
install -m644 bootstrap/{compiler,scan,rules,tables,pure,project,operator,precedence,punctuation}.gilt \
    bootstrap/{lexer,identifier}.proof bootstrap/{compiler,scan,byte_classes,operator_pairs,precedence}.in \
    bootstrap/{baseline,samples,elf,integer,lower,response,report}.gilt \
    bootstrap/{scalar.h,scalar.mjs,scalar.smt2} src/{runtime,native_io}.c \
    "$work/$name/bootstrap/"
cd "$work"
tar --format=ustar --sort=name --owner=0 --group=0 --numeric-owner --mtime=@0 \
    -cf - "$name/gilt" "$name/unions.gilt" "$name/bootstrap" "$name/licenses.txt" \
    "$name/COPYRIGHT-library.html" | gzip -n > "$name.tar.gz"
sha256sum "$name.tar.gz" > "$name.tar.gz.sha256"
cd "$source_dir"
git diff --quiet HEAD -- && [[ $(git rev-parse HEAD) == "$revision" ]] || {
    echo "Source changed during packaging" >&2
    exit 1
}
python3 scripts/linux_manifest.py write "$work/$name.tar.gz" "$work/$name"
mkdir "$output"
mv "$work/$name.tar.gz" "$work/$name.tar.gz.sha256" "$work/$name.tar.gz.json" "$output/"
