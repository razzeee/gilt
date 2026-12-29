import argparse
import gzip
import hashlib
import io
import os
from pathlib import Path
import platform
import re
import subprocess
import sys
import tarfile
import tempfile
import zlib

from linux_default import parse_json
from linux_manifest import digest
from package_trial import ROOT, encode


def build(checkout, target):
    checkout, target = checkout.resolve(), target.absolute()
    if any(target.resolve().is_relative_to(root) for root in (ROOT, checkout)):
        raise ValueError("keep private builds outside both checkouts")
    machine = Path("/etc/machine-id").read_text().strip()
    if not re.fullmatch("[0-9a-f]{32}", machine) or not int(machine, 16):
        raise ValueError("missing machine identity")
    host = hashlib.sha256(f"gilt-trial:{machine}".encode()).hexdigest()
    with tempfile.TemporaryDirectory() as directory:
        work = Path(directory).resolve()
        env = dict(PATH=os.environ["PATH"], HOME=str(work), TMPDIR=str(work),
                   LC_ALL="C", TZ="UTC", SOURCE_DATE_EPOCH="0", PYTHONDONTWRITEBYTECODE="1")
        subprocess.run([sys.executable, checkout / "scripts/package_trial.py", "write", target],
                       cwd=work, env=env, check=True)
        binary, = target.glob("*.tar.gz")
        metadata = Path(f"{binary}.json")
        manifest = parse_json(metadata.read_bytes())
        source = target / f"gilt-{manifest['version']}-source.tar.gz"
        subprocess.run([sys.executable, ROOT / "scripts/trial_source.py", binary, source],
                       cwd=work, env=env, check=True)
        record = dict(host=host, uid=os.geteuid(), directory=work.name,
                      revision=manifest["revision"], toolchain=manifest["toolchain"],
                      python=platform.python_version(), zlib=zlib.ZLIB_RUNTIME_VERSION,
                      sha256={p.name: digest(p) for p in (binary, metadata, source)})
        (target / "build.json").write_bytes(encode(record))


def offset(left, right):
    return next((i for i, (a, b) in enumerate(zip(left, right)) if a != b),
                min(len(left), len(right)))


def difference(expected, actual):
    left, right = expected.read_bytes(), actual.read_bytes()
    if left == right:
        return None
    index = offset(left, right)
    if expected.suffix == ".json":
        return dict(offset=index, field="manifest")
    if 4 <= index < 8:
        return dict(offset=index, field="gzip.mtime")
    if index < 10:
        return dict(offset=index, field="gzip.header")
    result = dict(offset=index, field="gzip.stream")
    try:
        a, b = gzip.decompress(left), gzip.decompress(right)
        if a != b:
            pos = offset(a, b)
            result.update(tar_offset=pos, field="tar.padding")
            with tarfile.open(fileobj=io.BytesIO(a)) as tar:
                for entry in tar:
                    if entry.offset <= pos < entry.offset_data + entry.size:
                        field = "tar.header" if pos < entry.offset_data else "tar.data"
                        result.update(entry=entry.name, field=field)
                        break
    except (OSError, EOFError, zlib.error, tarfile.TarError):
        result["field"] = "invalid archive"
    return result


def compare(binary, source, builds):
    metadata = Path(f"{binary}.json")
    files = binary, metadata, source
    report = dict(clean_rebuild="failed", independent_rebuild="pending", builds=[])
    try:
        manifest = parse_json(metadata.read_bytes())
        hashes = {p.name: digest(p) for p in files}
        report.update(sha256=hashes, revision=manifest["revision"], toolchain=manifest["toolchain"])
        for i, folder in enumerate(builds):
            if i == 2:
                report["independent_rebuild"] = "failed"
            record = parse_json((folder / "build.json").read_bytes())
            report["builds"].append(record)
            for path in files:
                diff = difference(path, folder / path.name)
                if diff:
                    report["mismatch"] = dict(build=i + 1, file=path.name, **diff)
                    return report
            for key in ("sha256", "revision", "toolchain"):
                if record[key] != report[key]:
                    raise ValueError(f"build {i + 1}: {key} mismatch")
            first = report["builds"][0]
            if not re.fullmatch("[0-9a-f]{64}", record["host"]):
                raise ValueError("invalid host identity")
            if type(record["uid"]) is not int or record["uid"] < 0:
                raise ValueError("invalid uid")
            for key in ("directory", "python", "zlib"):
                if not isinstance(record[key], str) or not record[key]:
                    raise ValueError(f"invalid {key}")
            for key in ("python", "zlib"):
                if record[key] != first[key]:
                    raise ValueError(f"build {i + 1}: {key} mismatch")
            if i == 1:
                if record["host"] != first["host"]:
                    raise ValueError("first two builds must use the same host")
                if record["uid"] == first["uid"] or record["directory"] == first["directory"]:
                    raise ValueError("use different users and build directories")
                report["clean_rebuild"] = "passed"
            if i == 2:
                if record["host"] == first["host"]:
                    raise ValueError("reused host for independent build")
                if any(record["directory"] == row["directory"] for row in report["builds"][:2]):
                    raise ValueError("reused build directory")
                report["independent_rebuild"] = "passed"
    except (OSError, ValueError, TypeError, KeyError) as error:
        report["error"] = str(error)
    return report


def main():
    parser = argparse.ArgumentParser(description="Rebuild private unsigned gilt trials")
    commands = parser.add_subparsers(dest="action", required=True)
    make = commands.add_parser("build")
    make.add_argument("checkout", type=Path)
    make.add_argument("target", type=Path)
    check = commands.add_parser("compare")
    check.add_argument("binary", type=Path)
    check.add_argument("source", type=Path)
    check.add_argument("first", type=Path)
    check.add_argument("second", type=Path)
    check.add_argument("independent", type=Path, nargs="?")
    args = parser.parse_args()
    if args.action == "build":
        build(args.checkout, args.target)
    else:
        builds = [args.first, args.second]
        if args.independent:
            builds.append(args.independent)
        report = compare(args.binary, args.source, builds)
        print(encode(report).decode(), end="")
        return int(report["independent_rebuild"] != "passed")


if __name__ == "__main__":
    try:
        raise SystemExit(main())
    except (ValueError, KeyError, OSError, subprocess.CalledProcessError) as error:
        raise SystemExit(f"trial reproduction: {error}")
