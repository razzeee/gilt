import json
from pathlib import Path
import subprocess
import sys
import tempfile


def smoke(work):
    root = Path(__file__).resolve().parents[1]
    stage = work / "stage"
    subprocess.run([root / "bootstrap/gilt", "bootstrap", stage], check=True)
    driver = stage / "gilt-driver"
    baseline = work / "reviewed.gilt"
    source = work / "source.gilt"
    reviewed = "fn keep(n:u8)->u8 ensures result==n; {n}"
    baseline.write_text(reviewed)
    source.write_text(reviewed)
    args = [source, "--baseline", baseline, "--json"]
    proof = json.loads(subprocess.check_output([driver, "prove", *args]))
    if proof["status"] != "passed" or proof["solver_checks"] < 1 or proof["diagnostics"]:
        raise SystemExit(f"smoke: expected a completed proof, got {proof}")
    out = work / "native"
    build = subprocess.check_output([driver, "build", *args, "--target", "native", "--out", out])
    if json.loads(build)["source_proof"]["status"] != "passed":
        raise SystemExit(f"smoke: expected a verified build, got {build!r}")
    result = subprocess.check_output([out / "program"], input=b"0 0\n0 255\n")
    if result != b"0\n255\n":
        raise SystemExit(f"smoke: expected 0 and 255, got {result!r}")
    print("verified keep: 0 and 255")

    source.write_text("fn keep(n:u8)->u8 ensures result==n; {if n==255 {0} else {n}}")
    failed = subprocess.run([driver, "prove", *args], stdout=subprocess.PIPE)
    errors = json.loads(failed.stdout)["diagnostics"]
    if (failed.returncode != 1 or len(errors) != 1 or errors[0].get("function") != "keep"
            or errors[0].get("expression") != "result==n"
            or errors[0].get("counterexample") != {"n": "255"}):
        raise SystemExit(f"smoke: expected counterexample n=255, got {failed.stdout!r}")
    print("counterexample: n=255")


if __name__ == "__main__":
    if len(sys.argv) != 1:
        raise SystemExit("usage: scripts/dev smoke")
    with tempfile.TemporaryDirectory() as work:
        try:
            smoke(Path(work))
        except subprocess.CalledProcessError as error:
            raise SystemExit(f"smoke: {error}: {error.stdout or b''}")
