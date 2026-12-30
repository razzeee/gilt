#!/usr/bin/env bash
set -euo pipefail

archive=$(realpath "${1:?pass the Linux archive}")
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
umask 022
tar -xzf "$archive" -C "$work"
root="$work/$(basename "$archive" .tar.gz)"

check() {
    python3 scripts/linux_manifest.py check "$archive" "$root"
}

drivers=(driver.c driver.gilt projects.gilt imperative.gilt preview.gilt editor.gilt rebuild.gilt modular.gilt named.gilt)
check
LC_ALL=C python3 - "$archive" "$root" "${drivers[@]}" <<'PY'
import hashlib, json, pathlib, platform, re, subprocess, sys, tarfile, tomllib

archive = pathlib.Path(sys.argv[1])
manifest = json.loads(pathlib.Path(f"{archive}.json").read_bytes())
package = tomllib.loads(pathlib.Path("Cargo.toml").read_text())["package"]
assert manifest["version"] == package["version"]
assert manifest["revision"] == subprocess.check_output(["git", "rev-parse", "HEAD"], text=True).strip()
assert manifest["host"] == "x86_64-unknown-linux-gnu"
assert manifest["rustc"] == subprocess.check_output(["rustc", "--version"], text=True).strip()
assert manifest["cargo"] == subprocess.check_output(["cargo", "--version"], text=True).strip()
assert manifest["lock_sha256"] == hashlib.sha256(pathlib.Path("Cargo.lock").read_bytes()).hexdigest()
assert manifest["archive_sha256"] == hashlib.sha256(archive.read_bytes()).hexdigest()
metadata = json.loads(subprocess.check_output([
    "cargo", "metadata", "--locked", "--format-version", "1", "--filter-platform", manifest["host"]
]))["resolve"]
root, = [node for node in metadata["nodes"] if node["id"] == metadata["root"]]
assert manifest["cargo_features"] == sorted(root["features"])
elf = subprocess.check_output(["objdump", "-p", pathlib.Path(sys.argv[2]) / "gilt"], text=True)
libraries = sorted(re.findall(r"^\s*NEEDED\s+(\S+)", elf, re.M))
versions = re.findall(r"\s0x00\s+\d+\s+GLIBC_([\d.]+)$", elf, re.M)
required = max(versions, key=lambda version: tuple(map(int, version.split("."))))

def check_runtime(runtime):
    assert runtime["libraries"] == libraries, libraries
    assert runtime["glibc_min"] == required, required

check_runtime(manifest["runtime"])
for change in ({"glibc_min": "2.17" if required != "2.17" else "2.16"}, {"libraries": []}):
    try:
        check_runtime(manifest["runtime"] | change)
    except AssertionError:
        continue
    raise SystemExit(f"Accepted wrong runtime: {change}")
assert "libc.so.6" in manifest["runtime"]["libraries"]
minimum = tuple(map(int, manifest["runtime"]["glibc_min"].split(".")))
assert (2, 0) <= minimum <= tuple(map(int, platform.libc_ver()[1].split(".")))
assert "z3" in manifest["prerequisites"]["prove"]
prerequisites = manifest["prerequisites"]
assert prerequisites["help_skills_samples"] == []
assert prerequisites["native"] == ["z3", "gcc", "as", "ld", "libc development files"]
assert prerequisites["native_llvm"] == ["z3", "clang", "ld", "libc development files"]
for target in ("linux_x86_64_direct", "web", "wasm"):
    assert prerequisites[target] == ["z3"], target
assert prerequisites["run_web_and_wasm_examples"] == ["node"]
with tarfile.open(archive) as tar:
    files = manifest["entries"].copy()
    for name in sys.argv[3:]:
        driver = f"bootstrap/{name}"
        member = f"{archive.name.removesuffix('.tar.gz')}/{driver}"
        assert tar.extractfile(member).read() == pathlib.Path(driver).read_bytes(), driver
    for member in tar:
        entry = files.pop(member.name.split("/", 1)[1])
        assert entry["type"] == ("directory" if member.isdir() else "file"), member.name
        assert entry["mode"] == member.mode and entry["size"] == member.size, member.name
        if member.isfile():
            assert entry["sha256"] == hashlib.sha256(tar.extractfile(member).read()).hexdigest(), member.name
    assert not files
PY

reject() {
    if check >"$work/error" 2>&1; then
        echo "Accepted a mismatch in $1" >&2
        exit 1
    fi
    grep -F "$1" "$work/error"
}

chmod 600 "$root/bootstrap/report.gilt"
reject "bootstrap/report.gilt: mode"
chmod 644 "$root/bootstrap/report.gilt"
mv "$root/bootstrap/response.gilt" "$work/"
reject "bootstrap/response.gilt: missing"
mv "$work/response.gilt" "$root/bootstrap/"
for driver in "${drivers[@]}"; do
    mv "$root/bootstrap/$driver" "$work/"
    reject "bootstrap/$driver: missing"
    mv "$work/$driver" "$root/bootstrap/"
done
touch "$root/unexpected"
reject "unexpected: unexpected"
rm "$root/unexpected"

candidate="$work/$(basename "$archive")"
cp "$archive" "$candidate"
CARGO_HOME=/cargo PYTHONPATH=scripts python3 - "$root" <<'PY'
from pathlib import Path
import sys
from linux_manifest import inventory

for writing in (True, False):
    inventory(Path(sys.argv[1]), writing)
PY
python3 scripts/linux_manifest.py write "$candidate" "$root"
check

repack() {
    (cd "$work" && tar -czf "$candidate" "$(basename "$root")"/*)
}

reject_write() {
    if python3 scripts/linux_manifest.py write "$candidate" "$root" 2>"$work/error"; then
        echo "Approved $1" >&2
        exit 1
    fi
    grep -F "$1" "$work/error"
}
touch "$root/bootstrap/private-trial.json"
repack
reject "bootstrap/private-trial.json: unexpected"
reject_write "bootstrap/private-trial.json: unexpected"
rm "$root/bootstrap/private-trial.json"
reject_write "bootstrap/private-trial.json: unexpected"
for driver in "${drivers[@]}"; do
    cp "$root/bootstrap/$driver" "$work/"
    printf '\n"/proc/self/fd/runner42/gilt"\n' >> "$root/bootstrap/$driver"
    repack
    reject_write "bootstrap/$driver: machine path"
    reject "bootstrap/$driver: machine path"
    mv "$work/$driver" "$root/bootstrap/"
done
cp "$root/gilt" "$work/"
printf '\0-I/cargo/registry/src/index.crates.io-0123456789abcdef/example-1.2.3/src/lib.rs\0' >> "$root/gilt"
printf '\0-iprefix/rustc/0123456789abcdef0123456789abcdef01234567/library/core/src/lib.rs\0' >> "$root/gilt"
printf '\0build-runner/src/main.rs\0vendor/-include/src/main.rs\0../build/src/main.rs\0' >> "$root/gilt"
printf '\0\x49\xb9/dev/ranL\x89\0/usr/lib/libSystem.B.dylibprogram.obj\0/nodefaultlib/machine:x64\0' >> "$root/gilt"
repack
python3 scripts/linux_manifest.py write "$candidate" "$root"
python3 scripts/linux_manifest.py check "$candidate" "$root"
reject_compiler_path() {
    cp "$work/gilt" "$root/"
    printf '\0%s\0' "$1" >> "$root/gilt"
    repack
    reject_write "gilt: machine path"
    reject "gilt: machine path"
}
for option in -iprefix -iwithprefix -iwithprefixbefore -I -L -B -F -R -o -MF -isystem -iquote -include -idirafter -isysroot -imacros -Wl,-rpath, --sysroot=; do
    reject_compiler_path "${option}/build/runner42/gilt/src/main.rs"
done
reject_compiler_path "/usr/libH"
reject_compiler_path "/usr/lib/libSystem.B.dylib/runner42"
reject_compiler_path "/nodefaultlib/runner42"
reject_compiler_path "/home/builder/private checkout/src/main.rs"
reject_compiler_path "/build/runner42/gilt/src/main.rs"
reject_compiler_path "/usr/libexec/buildbot/gilt/src/main.rs"
reject_compiler_path "/usr/lib/buildbot/gilt/src/main.rs"
reject_compiler_path "/cargo/registry/runner42/gilt/src/main.rs"
reject_compiler_path "/gilt/runner42/src/main.rs"
reject_compiler_path "/rustc/runner42/src/main.rs"
reject_compiler_path "/srv/ci/runner42/gilt/src/main.rs"
reject_compiler_path "/opt/buildbot/gilt/src/main.rs"
reject_compiler_path "/custom volume/runner/artifacts/output"
CARGO_HOME=/builder-cache reject_compiler_path "/builder-cache"
CARGO_HOME=/srv/ci/runner42/cargo reject_compiler_path "/srv/ci/runner42/cargo"
CARGO_HOME=/builder-cache reject_compiler_path "/builder-cache/registry"
CARGO_HOME=/cargo reject_compiler_path "/cargo"
CARGO_HOME=/cargo reject_compiler_path "/cargo/runner42/gilt/src/main.rs"
mv "$work/gilt" "$root/"
cp "$root/unions.gilt" "$work/"
printf X | dd of="$root/unions.gilt" conv=notrunc status=none
reject "unions.gilt: sha256"
mv "$work/unions.gilt" "$root/"
printf '#!/bin/sh\necho "gilt 999.0.0"\n' > "$root/gilt"
reject "gilt: sha256"
cp "$archive" "$candidate"
reject_write "readelf: Error:"
gcc -x c -o "$root/gilt" - <<'C'
#include <stdio.h>
#include <string.h>

int main(int argc, char **argv) {
    if (argc != 2 || strcmp(argv[1], "--version") != 0)
        return 1;
    puts("gilt 999.0.0");
    return 0;
}
C
reject_write "gilt --version: expected gilt "
grep -F "got gilt 999.0.0" "$work/error"
