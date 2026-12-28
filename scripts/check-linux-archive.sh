#!/usr/bin/env bash
set -euo pipefail

work=$(realpath "$(mktemp -d)")
trap 'rm -rf "$work"' EXIT
mkdir "$work"/{bin,cc,checkout,archive}
tar -xzf "${1:?pass the Linux archive}" -C "$work/archive"
cd "$(dirname "$0")/.."
python3 scripts/check_linux_offline.py "$work"/archive/gilt-*/
git archive HEAD bootstrap src/runtime.c src/native_io.c examples/transfer.{proof,contracts.json} |
    tar -xf - -C "$work/checkout"
mv "$work/checkout/examples/"transfer.* "$work/"
for tool in cat chmod cmp cp dirname mkdir mktemp mv rm timeout uname wc z3; do
    path=$(type -P "$tool")
    ln -s "$path" "$work/bin/$tool"
done
for tool in as gcc ld sed; do
    path=$(type -P "$tool")
    ln -s "$path" "$work/cc/$tool"
done
cd "$work"/archive/gilt-*/
./gilt --version
./gilt samples unions.gilt
rm ./gilt
mv unions.gilt "$work/"
archive=$PWD
cd "$work"

standalone() {
    env -i PATH="$work/bin" TMPDIR="$work" "$@"
}

with_cc() {
    env -i PATH="$work/bin:$work/cc" TMPDIR="$work" "$@"
}

stage_modes() (
    cd "$1"
    shopt -s dotglob
    for file in ./*; do
        if [[ ! -f $file || -L $file ]]; then
            echo "Expected a regular file: $PWD/$file" >&2
            exit 1
        fi
    done
    stat -c '%n %a' . ./*
)

compare() {
    diff -qr --no-dereference "$1" "$2"
    stage_modes "$1" > first.modes
    stage_modes "$2" > second.modes
    diff -u first.modes second.modes
}

mv "$archive/bootstrap/response.gilt" .
if with_cc "$archive/bootstrap/gilt" bootstrap stage1 2>error; then
    echo "Bootstrap succeeded without response.gilt" >&2
    exit 1
fi
grep -F response.gilt error
test ! -e stage1
mv response.gilt "$archive/bootstrap/"

for origin in checkout archive; do
    source=$work/checkout
    if [[ $origin == archive ]]; then source=$archive; fi
    echo "Comparing C and direct stages from $origin"
    with_cc "$source/bootstrap/gilt" bootstrap stage1
    rm -rf "$work/$origin"
    with_cc stage1/gilt rebuild stage2 --backend c
    compare stage1 stage2
    standalone stage1/gilt rebuild direct1 --backend direct
    standalone direct1/gilt rebuild direct2 --backend direct
    compare direct1 direct2
    printf '\n' >> direct1/byte_classes.in
    if standalone direct1/gilt rebuild rejected --backend direct 2>error; then
        echo "Rebuild succeeded with a changed scanner table" >&2
        exit 1
    fi
    grep -Fx 'gilt: stale byte_classes' error
    test ! -e rejected
    mv stage2 "$origin-c"
    mv direct2 "$origin-direct"
    rm -rf stage1 direct1
done

rm -rf cc
for backend in c direct; do
    compare "checkout-$backend" "archive-$backend"
    for origin in checkout archive; do
        echo "Proving transfer with $origin-$backend"
        standalone "$origin-$backend/gilt" prove transfer.proof --baseline transfer.contracts.json |
            grep -Fx 'passed: 15 solver checks'
    done
done
standalone archive-c/gilt prove unions.gilt
