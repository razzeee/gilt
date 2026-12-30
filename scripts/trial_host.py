import argparse
from contextlib import redirect_stdout
from datetime import date
import hashlib
import io
import json
import os
from pathlib import Path
import re
import shutil
import socket
import subprocess
import sys
import tarfile
import tempfile

from linux_manifest import digest
from trial_inputs import check_runtime
from trial_stages import HOST, installation_digest
from verify_linux import install


TOOLS = ("as", "gcc", "ld", "sed", "sha256sum", "z3")


def exercise(work, root, metadata, report):
    checks = report["checks"]
    tools = work / "bin"
    tools.mkdir()
    env = dict(PATH=str(tools), HOME=str(work), TMPDIR=str(work), LC_ALL="C", TZ="UTC",
               SOURCE_DATE_EPOCH="0")
    driver = root / "gilt"
    examples = root / "examples"
    transfer = examples / "transfer.gilt"
    proof = ["prove", transfer, "--baseline", examples / "transfer.contracts.json"]
    probe = work / "high.gilt"
    baseline = work / "baseline.gilt"
    contract = b"fn high(x:u64)->bool ensures result==(x>4294967296); {x>4294967296}\n"
    probe.write_bytes(contract)
    baseline.write_bytes(contract)
    output = work / "output"
    build = ["build", probe, "--baseline", baseline, "--out", output, "--backend"]

    def run(*command, code=0, prefix=()):
        result = subprocess.run([*prefix, driver, *command], cwd=work, env=env, capture_output=True)
        if result.returncode != code:
            raise ValueError(f"{command}: exit {result.returncode}: {result.stderr!r}")
        return result.stdout if not code or "--json" in command else result.stderr

    def samples(prefix=()):
        if run("samples", transfer, prefix=prefix).strip() != b"examples passed: 7":
            raise ValueError("expected seven transfer examples")

    def native(backend):
        run(*build, backend)
        actual = subprocess.check_output([output / "program"], cwd=work, env=env,
                                         input=b"0 0\n0 4294967296\n0 4294967297\n0 18446744073709551615\n")
        if actual != b"0\n0\n1\n1\n":
            raise ValueError(f"{backend}: wrong u64 results: {actual!r}")
        shutil.rmtree(output)

    if run("--version").strip() != f"gilt {metadata['version']}".encode():
        raise ValueError("unexpected installed version")
    if hashlib.sha256(run("skills")).hexdigest() != metadata["inputs"]["skills/gilt-standalone/SKILL.md"]:
        raise ValueError("installed guide differs from reviewed input")
    samples()
    if run("samples", examples / "eligibility.gilt").strip() != b"examples passed: 2":
        raise ValueError("expected two eligibility examples")
    checks["offline"] = "passed"
    for name in TOOLS:
        path = shutil.which(name, path=os.confstr("CS_PATH") if name == "sha256sum" else None)
        if not path:
            raise ValueError(f"missing {name}")
        (tools / name).symlink_to(Path(path).absolute())
    if run(*proof).strip() != b"passed: 15 solver checks":
        raise ValueError("incomplete transfer proof")
    native("direct")
    native("c")
    probe.write_bytes(contract.replace(b"{x>4294967296}", b"{x>4294967295}"))
    failure = run(*build, "direct", code=1)
    if (not failure.endswith(b"counterexample: high at bytes 29..51: result==(x>4294967296)\nx=4294967296\n")
            or output.exists() or baseline.read_bytes() != contract):
        raise ValueError(f"expected rejection at x=4294967296: {failure!r}")
    probe.write_bytes(contract)
    checks["native"] = "passed"

    checks["without"] = []
    for name in TOOLS:
        tool = tools / name
        target = tool.readlink()
        tool.unlink()
        prefix = []
        if name == "sha256sum":
            prefix = ["/usr/bin/unshare", "--mount", "--propagation", "private",
                      "/bin/sh", "-ec", '"$1" --bind /dev/null "$2"; shift 2; exec "$@"',
                      "mask", "/usr/bin/mount", str(target.resolve())]
        samples(prefix)
        if name == "sha256sum":
            error = json.loads(run("prove", probe, "--baseline", baseline, "--json", code=2, prefix=prefix))
            if (error["status"] != "incomplete" or error["diagnostics"][0]["code"] != "missing-dependency"
                    or "sha256sum" not in error["diagnostics"][0]["message"]):
                raise ValueError(f"expected missing sha256sum: {error}")
        elif name == "z3":
            error = run(*proof, code=2)
            if b"[missing-dependency]: missing Z3" not in error:
                raise ValueError(f"expected missing Z3: {error!r}")
        elif name == "sed":
            if b"rebuild command failed: sed" not in run("rebuild", output, "--backend", "c", code=2):
                raise ValueError("expected missing sed")
        else:
            error = run(*build, "c", code=2)
            expected = b"[missing-dependency]: missing C compiler" if name == "gcc" else b"C compiler failed"
            if expected not in error:
                raise ValueError(f"without {name}: {error!r}")
            native("direct")
        tool.symlink_to(target)
        checks["without"].append(name)

    checks["stages"] = {}
    for route, expected in report["expected_stages"].items():
        stage = work / route
        if run("rebuild", stage, "--backend", route).strip() != b"passed: 16 solver checks":
            raise ValueError(f"{route}: incomplete scanner proof")
        checks["stages"][route] = installation_digest(stage)
        if checks["stages"][route] != expected:
            raise ValueError(f"{route}: rebuilt stage SHA-256 mismatch")
        driver = stage / "gilt-driver"
        samples()
        native("direct")
        driver = root / "gilt"


def at_supported_minimum(runtime, glibc):
    check_runtime(runtime)
    return glibc == "glibc " + runtime["glibc_min"]


def main():
    parser = argparse.ArgumentParser(description="Exercise a private standalone trial offline")
    parser.add_argument("archive", type=Path)
    parser.add_argument("source", type=Path)
    parser.add_argument("--clean", action="store_true", help="confirm a clean offline host")
    for name in ("manifest", "source", "c", "direct"):
        parser.add_argument(f"--{name}-sha256", required=True)
    parser.add_argument("--mode", required=True,
                        choices=("unavailable", "cross-built", "translated", "emulated", "native"))
    args = parser.parse_args()
    manifest = Path(f"{args.archive}.json").read_bytes()
    if hashlib.sha256(manifest).hexdigest() != args.manifest_sha256:
        parser.error("manifest SHA-256 mismatch")
    metadata = json.loads(manifest)
    if metadata["host"] != HOST or metadata["route"] != "c" or metadata["name"] != "gilt":
        parser.error("expected a standalone C trial for " + HOST)
    if digest(args.archive) != metadata["archive_sha256"]:
        parser.error("archive SHA-256 mismatch")
    raw = args.source.read_bytes()
    if hashlib.sha256(raw).hexdigest() != args.source_sha256:
        parser.error("source SHA-256 mismatch")
    with tarfile.open(fileobj=io.BytesIO(raw)) as source:
        root = f"gilt-{metadata['version']}-source"
        if source.extractfile(f"{root}/trial.json").read() != manifest:
            parser.error("source lock differs from trial manifest")
    glibc = os.confstr("CS_GNU_LIBC_VERSION") if args.mode == "native" else None
    at_minimum = at_supported_minimum(metadata["runtime"], glibc)
    stages = dict(c=args.c_sha256, direct=args.direct_sha256)
    if any(not re.fullmatch("[0-9a-f]{64}", value) for value in stages.values()):
        parser.error("expected independent stage SHA-256 digests")
    report = dict(date=date.today().isoformat(), mode=args.mode, host=HOST,
                  archive_sha256=metadata["archive_sha256"], manifest_sha256=args.manifest_sha256,
                  source_sha256=args.source_sha256, revision=metadata["revision"],
                  glibc_min=metadata["runtime"]["glibc_min"],
                  glibc_required=metadata["runtime"]["glibc_required"], expected_stages=stages,
                  clean=args.clean, checks={}, qualified=False)
    if args.mode == "native":
        report["glibc"] = glibc
        try:
            if any(name != "lo" for _, name in socket.if_nameindex()):
                raise ValueError("disconnect external network interfaces before running")
            with tempfile.TemporaryDirectory() as directory:
                work = Path(directory).resolve()
                prefix = work / "prefix"
                prefix.mkdir(mode=0o700)
                with redirect_stdout(sys.stderr):
                    install(argparse.Namespace(archive=args.archive, prefix=prefix, host=HOST,
                                               trial=False, activate=False, remove=False),
                            metadata, standalone=True)
                exercise(work, prefix / args.archive.name.removesuffix(".tar.gz"), metadata, report)
            report["qualified"] = args.clean and at_minimum
        except (OSError, ValueError, subprocess.CalledProcessError) as error:
            report["error"] = str(error)
    print(json.dumps(report, sort_keys=True))
    return 0 if report["qualified"] else 1


if __name__ == "__main__":
    try:
        sys.exit(main())
    except (ValueError, KeyError, OSError, tarfile.TarError) as error:
        sys.exit(f"trial host: {error}")
