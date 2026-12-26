#!/usr/bin/env bash
set -euo pipefail

output=$(realpath -m "${1:?pass a new output directory}")
cd "$(dirname "$0")/.."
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
cd "$work"
tar --format=ustar --owner=0 --group=0 --numeric-owner --mtime=@0 \
    -cf - "$name/gilt" "$name/unions.gilt" | gzip -n > "$name.tar.gz"
sha256sum "$name.tar.gz" > "$name.tar.gz.sha256"
mkdir "$output"
mv "$name.tar.gz" "$name.tar.gz.sha256" "$output/"
