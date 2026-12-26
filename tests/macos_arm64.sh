set -euo pipefail

fail() {
    echo "macos-arm64: $1" >&2
    exit 1
}

command -v codesign >/dev/null || fail "missing codesign for signature verification"
[[ $(uname -sm) == 'Darwin arm64' ]] || fail "execution requires macOS on Apple silicon"
xcrun --show-sdk-path || fail "missing macOS SDK for inspection"
uname -a
file "$1/program"
lipo -verify_arch arm64 "$1/program" || fail "expected an ARM64 Mach-O executable"
otool -L "$1/program"
codesign --verify --strict --verbose=2 "$1/program" || fail "invalid or missing ad hoc signature"
python3 - "$1" <<'PY'
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys

app = Path(sys.argv[1]).resolve()
program = app / "program"
artifact, = json.loads((app / "build.json").read_text())["artifacts"]
digest = hashlib.sha256(program.read_bytes()).hexdigest()
if artifact["sha256"] != digest or artifact["target"] != "macos-arm64" or artifact["backend"] != "direct":
    sys.exit("macos-arm64: artifact does not match the direct build")
print(json.dumps(dict(commit=os.getenv("GITHUB_SHA"), stage="production",
                      execution="native", sha256=digest, artifact=artifact)), flush=True)

def check(data, expected, status):
    result = subprocess.run([program], input=data, capture_output=True, timeout=15)
    print(json.dumps(dict(stdin=data.decode(), expected=expected.decode(),
                          stdout=result.stdout.decode(errors="replace"),
                          stderr=result.stderr.decode(errors="replace"),
                          status=result.returncode, expected_status=status)))
    if (result.stdout, result.stderr, result.returncode) != (expected, b"", status):
        sys.exit("macos-arm64: unexpected executable result")

check("\n".join(f"0 +{x}" for x in range(256)).encode(),
      b"".join(b"%d\n" % x for x in range(255, -1, -1)), 0)
for invalid in [b"0 256", b"0 -1", b"1 0", b"0", b"0 +", b"0 1x"]:
    check(invalid, b"", 4)
PY
