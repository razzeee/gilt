#!/usr/bin/env bash
set -euo pipefail

source_archive=$(realpath "${1:?pass the Linux archive}")
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
export HOME="$work"
unset SSH_AUTH_SOCK GILT_NATIVE_CACHE GILT_PROOF_CACHE
archive="$work/$(basename "$source_archive")"
cp "$source_archive" "$archive"
cp "$source_archive.json" "$archive.json"
revision=$(git rev-parse HEAD)
host=x86_64-unknown-linux-gnu
ssh-keygen -q -t ed25519 -N '' -C rehearsal -f "$work/publisher"
printf 'gilt %s\n' "$(cat "$work/publisher.pub")" > "$work/allowed_signers"
ssh-keygen -Y sign -f "$work/publisher" -n gilt-release "$archive.json"

verify() {
    python3 scripts/verify_linux.py "$archive" --allowed-signers "$work/allowed_signers" \
        --revision "$revision" --host "$host" "$@"
}

verify

prefix="$work/user prefix"
manual="$work/manual extraction"
mkdir -m 700 "$prefix" "$manual"
verify --prefix "$prefix"
cp "$source_archive.sha256" "$archive.sha256"
(cd "$work" && sha256sum -c *.sha256)
tar -xzf "$archive" -C "$manual"
name=$(basename "$archive" .tar.gz)
diff -r "$manual/$name" "$prefix/$name"
"$prefix/$name/gilt" --version
"$manual/$name/gilt" --version
verify --prefix "$prefix" --activate
"$prefix/gilt" --version
previous=$(readlink "$prefix/gilt")
verify --prefix "$prefix" --trial
trial="$prefix/trial-$name"
"$trial/gilt" skills | cmp - skills/gilt/SKILL.md
"$trial/stage/gilt-driver" samples "$trial/unions.gilt" | grep -Fx 'examples passed: 1'
test "$(readlink "$prefix/gilt")" = "$previous"
"$prefix/gilt" samples "$trial/unions.gilt" | grep -F '1 tests passed'
diff -r "$manual/$name/bootstrap" "$trial/bootstrap"

reject() {
    if verify "${@:2}" >"$work/error" 2>&1; then
        echo "Accepted $1" >&2
        exit 1
    fi
    grep -F "$1" "$work/error"
}

ssh-keygen -q -t ed25519 -N '' -C other -f "$work/other"
mv "$work/allowed_signers" "$work/trusted"
printf 'gilt %s\n' "$(cat "$work/other.pub")" > "$work/allowed_signers"
reject "publisher signature verification failed"
mkdir -m 700 "$work/rejected"
reject "publisher signature verification failed" --prefix "$work/rejected"
reject "publisher signature verification failed" --prefix "$work/rejected" --trial
test ! -e "$work/rejected/trial-$name"
test ! -e "$work/rejected/$name"
mv "$work/trusted" "$work/allowed_signers"
revision=0000000000000000000000000000000000000000 reject "revision mismatch"
host=aarch64-unknown-linux-gnu reject "host mismatch"
printf X >> "$archive"
sha256sum "$archive" > "$archive.sha256"
sha256sum -c "$archive.sha256"
reject "archive_sha256 mismatch"
printf ' ' >> "$archive.json"
reject "publisher signature verification failed"
