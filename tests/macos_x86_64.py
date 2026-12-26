import hashlib
import json
import os
from pathlib import Path
import platform
import subprocess
import sys

app = Path(sys.argv[1]).resolve()
program = app / "program"
host = platform.machine()
print(platform.platform(), host)
if platform.system() != "Darwin" or host not in ("arm64", "x86_64"):
    sys.exit("macos-x86_64: expected a macOS runner")
mode = "translated" if host == "arm64" else "native"
if mode != sys.argv[2]:
    sys.exit("macos-x86_64: runner architecture does not match the execution mode")
if mode == "translated":
    probe = subprocess.check_output(
        ["arch", "-x86_64", "sysctl", "-n", "sysctl.proc_translated"]
    )
    if probe.strip() != b"1":
        sys.exit("macos-x86_64: Rosetta translation unavailable")
elif subprocess.check_output(["sysctl", "-in", "sysctl.proc_translated"]).strip() == b"1":
    sys.exit("macos-x86_64: translated process on the Intel runner")

subprocess.run(["xcrun", "--show-sdk-path"], check=True)
subprocess.run(["file", program], check=True)
arch = subprocess.check_output(["lipo", "-archs", program], text=True).strip()
if arch != "x86_64":
    sys.exit("macos-x86_64: expected a thin x86-64 executable")
subprocess.run(["otool", "-L", program], check=True)
subprocess.run(["codesign", "--verify", "--strict", "--verbose=2", program], check=True)
artifact, = json.loads((app / "build.json").read_text())["artifacts"]
digest = hashlib.sha256(program.read_bytes()).hexdigest()
if (artifact["sha256"], artifact["target"], artifact["backend"]) != (
    digest, "macos-x86_64", "direct"
):
    sys.exit("macos-x86_64: artifact does not match the direct build")


def check(data, expected, status):
    result = subprocess.run([program], input=data, capture_output=True, timeout=15)
    print(json.dumps(dict(
        commit=os.getenv("GITHUB_SHA"), stage="production", host=host,
        os=platform.platform(), architecture=arch, execution=mode, artifact=artifact,
        stdin=data.decode(), expected=expected.decode(), expected_status=status,
        stdout=result.stdout.decode(errors="replace"),
        stderr=result.stderr.decode(errors="replace"), status=result.returncode,
    )))
    if (result.stdout, result.stderr, result.returncode) != (expected, b"", status):
        sys.exit("macos-x86_64: unexpected executable result")


check("\n".join(f"0 +{x}" for x in range(256)).encode(),
      b"".join(b"%d\n" % x for x in range(255, -1, -1)), 0)
for invalid in [b"0 256", b"0 -1", b"1 0", b"0", b"0 +", b"0 1x"]:
    check(invalid, b"", 4)
