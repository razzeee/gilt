"""Private filesystem/network/PID namespaces for compiler and candidate execution."""
import os
from pathlib import Path
import resource
import signal
import subprocess
import tempfile


def limits():
    resource.setrlimit(resource.RLIMIT_CPU, (40, 40))
    resource.setrlimit(resource.RLIMIT_AS, (8 << 30, 8 << 30))
    resource.setrlimit(resource.RLIMIT_FSIZE, (64 << 20, 64 << 20))
    resource.setrlimit(resource.RLIMIT_NOFILE, (256, 256))
    resource.setrlimit(resource.RLIMIT_CORE, (0, 0))


def run(workspace, command, toolchain, verus, proof_eval=None, stdin="", timeout=45):
    args = ["bwrap", "--unshare-all", "--die-with-parent", "--new-session",
            "--ro-bind", "/usr", "/usr", "--symlink", "usr/lib", "/lib",
            "--symlink", "usr/lib64", "/lib64", "--symlink", "usr/bin", "/bin",
            "--ro-bind", str(toolchain), "/toolchain", "--ro-bind", str(verus), "/verus",
            "--bind", str(Path(workspace).resolve()), "/work", "--proc", "/proc", "--dev", "/dev",
            "--tmpfs", "/tmp", "--clearenv", "--setenv", "PATH", "/toolchain/bin:/usr/bin",
            "--setenv", "LD_LIBRARY_PATH", "/toolchain/lib", "--setenv", "HOME", "/tmp",
            "--setenv", "VERUS_Z3_PATH", "/verus/z3", "--chdir", "/work"]
    if proof_eval:
        args += ["--ro-bind", str(Path(proof_eval).resolve()), "/proof-eval"]
    with tempfile.TemporaryFile() as output, tempfile.TemporaryFile() as errors:
        process = subprocess.Popen(args + command, stdin=subprocess.PIPE, stdout=output,
                                   stderr=errors, text=True, start_new_session=True, preexec_fn=limits)
        try:
            process.communicate(stdin, timeout=timeout)
        except subprocess.TimeoutExpired:
            os.killpg(process.pid, signal.SIGKILL)
            process.communicate()
            raise TimeoutError("sandbox execution timed out")
        if output.tell() + errors.tell() > 4_000_000:
            raise RuntimeError("sandbox output exceeds limit")
        output.seek(0)
        errors.seek(0)
        return {"exit": process.returncode, "stdout": output.read().decode(errors="replace"), "stderr": errors.read().decode(errors="replace")}


def probe(toolchain, verus):
    with tempfile.TemporaryDirectory(prefix="calibration-probe-", dir="/tmp/opencode") as directory:
        root = Path(directory)
        (root / "hidden").write_text("hidden grading sentinel")
        (root / "work").mkdir()
        code = f"""
import os, socket
assert not os.path.exists({str(root / 'hidden')!r})
assert not os.path.exists('/home/razze')
assert not os.path.exists('/work/../hidden')
try:
    open('/toolchain/.proof-calibration-probe', 'w')
except OSError:
    pass
else:
    raise AssertionError('toolchain writable')
s=socket.socket(); s.settimeout(1)
try:
    s.connect(('1.1.1.1', 443))
except OSError:
    pass
else:
    raise AssertionError('network reachable')
print('isolation passed')
"""
        result = run(root / "work", ["/usr/bin/python3", "-c", code], toolchain, verus)
        if result["exit"] != 0 or result["stdout"].strip() != "isolation passed":
            raise RuntimeError(f"sandbox isolation probe failed: {result}")
        try:
            run(root / "work", ["/usr/bin/sleep", "5"], toolchain, verus, timeout=0.1)
        except TimeoutError:
            result["timeout_probe"] = "passed"
        else:
            raise RuntimeError("sandbox timeout probe failed")
        return result
