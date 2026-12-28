#!/usr/bin/env bash
set -euo pipefail

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
tar -xzf "${1:?pass the Linux archive}" -C "$work"
mkdir "$work/bin"
for tool in as cat cmp cp dirname gcc ld mkdir mktemp mv rm sed timeout wc z3; do
    path=$(type -P "$tool")
    ln -s "$path" "$work/bin/$tool"
done
cd "$work"/gilt-*/
./gilt --version
./gilt samples unions.gilt
rm ./gilt

standalone() {
    env -i PATH="$work/bin" TMPDIR="$work" "$@"
}

mv bootstrap/response.gilt "$work/"
if standalone bootstrap/gilt bootstrap stage1 2>"$work/error"; then
    echo "Bootstrap succeeded without response.gilt" >&2
    exit 1
fi
grep -F response.gilt "$work/error"
test ! -e stage1
mv "$work/response.gilt" bootstrap/
standalone bootstrap/gilt bootstrap stage1
standalone stage1/gilt rebuild stage2
diff -qr stage1 stage2
standalone stage2/gilt prove unions.gilt
