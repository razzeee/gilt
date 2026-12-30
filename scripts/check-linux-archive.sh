#!/usr/bin/env bash
set -euo pipefail

work=$(realpath "$(mktemp -d)")
trap 'rm -rf "$work"' EXIT
origins=(archive)
repo=
if [[ ${1:-} == --bootstrap-only ]]; then
    shift
else
    origins+=(checkout)
    repo=$(realpath "$(dirname "$0")/..")
fi
mkdir "$work"/{bin,seed,cc,archive}
tar -xzf "${1:?pass the Linux archive}" -C "$work/archive"
link_tools() {
    local dir=$1 tool path
    shift
    for tool in "$@"; do
        path=$(type -P "$tool") || {
            echo "bootstrap: missing $tool" >&2
            exit 1
        }
        ln -s "$path" "$work/$dir/$tool"
    done
}
link_tools bin z3
link_tools seed cat cmp cp dirname mkdir mktemp mv rm
link_tools cc as gcc ld sed
cd "$work"/archive/gilt-*/
if [[ -n $repo ]]; then
    python3 "$repo/scripts/check_linux_offline.py" "$PWD"
    ./gilt --version
    ./gilt samples unions.gilt
fi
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

bootstrap() {
    env -i PATH="$work/bin:$work/cc:$work/seed" TMPDIR="$work" "$1/bootstrap/gilt" bootstrap "$2"
}

check_stage() {
    if [[ -e $1/gilt || -L $1/gilt ]]; then
        echo "Unexpected installed shell: $1/gilt" >&2
        exit 1
    fi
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

check_missing() {
    local input=$1 expected=$2 status=0
    mv "$input" missing
    bootstrap "$archive" rejected 2>error || status=$?
    if [[ $status == 0 ]]; then
        echo "Bootstrap succeeded without $input" >&2
        exit 1
    fi
    if [[ $input == */response.gilt ]]; then
        grep -F "$expected" error || { cat error >&2; exit 1; }
    elif [[ $status != 2 || $(<error) != "$expected" ]]; then
        cat error >&2
        exit 1
    fi
    [[ ! -e rejected && ! -L rejected ]]
    compare previous stage1
    mv missing "$input"
}

check_seed_tools() {
    local tool
    cp -a stage1 previous
    check_missing "$archive/bootstrap/response.gilt" response.gilt
    for tool in bin/* cc/* seed/*; do
        check_missing "$tool" "gilt: C bootstrap: missing ${tool##*/}"
    done
    rm -rf previous
}

for origin in "${origins[@]}"; do
    source=$archive
    if [[ $origin == checkout ]]; then
        source=$work/checkout
        mkdir "$source"
        git -C "$repo" archive HEAD bootstrap src/runtime.c src/runtime/http.c src/web/json.js src/native_io.c src/native_strings.{h,c} examples/transfer.{gilt,contracts.json} |
            tar -xf - -C "$source"
        mv "$source/examples/"transfer.* "$work/"
    fi
    echo "Comparing C and direct stages from $origin"
    bootstrap "$source" stage1
    if [[ $origin == archive ]]; then check_seed_tools; fi
    rm -rf "$work/$origin"
    check_stage stage1
    with_cc stage1/gilt-driver rebuild stage2 --backend c
    check_stage stage2
    compare stage1 stage2
    standalone stage1/gilt-driver rebuild direct1 --backend direct
    check_stage direct1
    standalone direct1/gilt-driver rebuild direct2 --backend direct
    check_stage direct2
    compare direct1 direct2
    with_cc stage2/gilt-driver rebuild next-c
    check_stage next-c
    compare stage1 next-c
    standalone stage2/gilt-driver rebuild next-direct --backend direct
    check_stage next-direct
    compare direct2 next-direct
    printf '\n' >> direct1/byte_classes.in
    if standalone direct1/gilt-driver rebuild rejected --backend direct 2>error; then
        echo "Rebuild succeeded with a changed scanner table" >&2
        exit 1
    fi
    grep -Fx 'gilt: stale byte_classes.in' error
    test ! -e rejected
    mv stage2 "$origin-c"
    mv direct2 "$origin-direct"
    rm -rf stage1 direct1
    for backend in c direct; do
        mv "next-$backend" "$origin-driver-$backend"
        standalone "$origin-driver-$backend/gilt-driver" prove unions.gilt
    done
done

rm -rf cc
standalone archive-c/gilt-driver prove unions.gilt
if [[ -z $repo ]]; then exit 0; fi
for backend in c direct; do
    compare "checkout-$backend" "archive-$backend"
    compare "checkout-driver-$backend" "archive-driver-$backend"
    for origin in checkout archive; do
        echo "Proving transfer with $origin-$backend"
        standalone "$origin-$backend/gilt-driver" prove transfer.gilt --baseline transfer.contracts.json |
            grep -Fx 'passed: 15 solver checks'
    done
done
