set -euo pipefail

fail() {
    echo "macos-arm64 sharedlib: $1" >&2
    exit 1
}

command -v codesign >/dev/null || fail "missing codesign for signature verification"
[[ $(uname -sm) == 'Darwin arm64' ]] || fail "execution requires macOS on Apple silicon"
xcrun --sdk macosx --show-sdk-path || fail "missing macOS SDK"
xcrun --sdk macosx clang --version || fail "missing Apple Clang"
uname -a
client=$PWD/tests/macos_dylib/client.c
cd "$1"
file libprogram.dylib
lipo libprogram.dylib -verify_arch arm64 || fail "expected an ARM64 dylib"
otool -L libprogram.dylib
codesign --verify --strict --verbose=2 libprogram.dylib || fail "invalid or missing ad hoc signature"
nm -gUj libprogram.dylib | LC_ALL=C sort > exports.txt
diff -u <(printf '%s\n' _gilt_abi_version _gilt_v1_flag) exports.txt
xcrun --sdk macosx clang -arch arm64 -std=c11 -Wall -Wextra -Werror -I. "$client" -o client
file client
python3 - <<'PY'
import hashlib, json, os, subprocess
from pathlib import Path

artifacts = json.loads(Path("build.json").read_text())["artifacts"]
assert {a["path"] for a in artifacts} == {"libprogram.dylib", "program.h"}
for a in artifacts:
    assert hashlib.sha256(Path(a["path"]).read_bytes()).hexdigest() == a["sha256"]
    assert a["target"] == "macos-arm64" and a["backend"] == "llvm"
    assert a["abi"] == "aarch64-apple-darwin-gilt-v1" and a["execution"] == "not-run"
result = subprocess.run(["./client"], capture_output=True, text=True, timeout=15)
print(json.dumps(dict(commit=os.getenv("GITHUB_SHA"), stage="production",
                      execution="native", artifacts=artifacts, expected_status=0,
                      expected={"flag(2..255)": 1, "flag(0)": 2, "flag(1,NULL)": 1,
                                "flag(1) after each error class": [0, 1]},
                      status=result.returncode, stdout=result.stdout, stderr=result.stderr)))
result.check_returncode()
PY
