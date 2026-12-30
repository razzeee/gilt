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
from trial_inputs import INPUTS


IMAGE = r"[a-z0-9][a-z0-9._/-]*@sha256:[0-9a-f]{64}"
USERS = {"primary": (2001, 2002), "independent": (2003,)}


def containers(job, image):
    if job not in USERS or not re.fullmatch(IMAGE, image):
        raise ValueError("expected a trial job and digest-pinned image")
    return [
        ["docker", "create", "--pull=never", "--network=none", "--cap-drop=ALL",
         "--security-opt=no-new-privileges", f"--user={uid}:{uid}",
         f"--mount=type=bind,src={ROOT},dst=/input,readonly",
         "--entrypoint=python3", image, "-B", "/input/scripts/reproduce_trial.py",
         "container-build", f"/tmp/build-{uid}"]
        for uid in USERS[job]
    ]


def run_job():
    env = os.environ
    if (env.get("GITHUB_ACTIONS") != "true" or env.get("TRIAL_PRIVATE") != "true"
            or env.get("RUNNER_ENVIRONMENT") != "github-hosted"):
        raise ValueError("requires a private GitHub-hosted job")
    job = env["GITHUB_JOB"]
    image = env["TRIAL_IMAGE"]
    inputs = dict(revision=env["GITHUB_SHA"], image=image, repository=env["GITHUB_REPOSITORY"],
                  run=env["GITHUB_RUN_ID"], attempt=env["GITHUB_RUN_ATTEMPT"])
    check_inputs(inputs)
    commands = containers(job, image)
    revision = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=ROOT, text=True).strip()
    if revision != inputs["revision"] or subprocess.check_output(
            ["git", "status", "--porcelain", "--ignored", "--untracked-files=all"], cwd=ROOT):
        raise ValueError("expected a clean checkout of the selected revision")
    destination = Path(env["RUNNER_TEMP"]) / "trial"
    destination.mkdir(mode=0o700)
    subprocess.run(["docker", "pull", image], check=True)
    for uid, command in zip(USERS[job], commands):
        container = subprocess.check_output(command, text=True).strip()
        try:
            info, = parse_json(subprocess.check_output(["docker", "inspect", container]))
            mount, = info["Mounts"]
            if (mount["RW"] or mount["Source"] != str(ROOT) or mount["Destination"] != "/input"
                    or info["HostConfig"]["NetworkMode"] != "none" or info["Config"]["Image"] != image):
                raise ValueError("unexpected container inputs")
            subprocess.run(["docker", "start", "-a", container], check=True)
            output = destination / str(uid)
            subprocess.run(["docker", "cp", f"{container}:/tmp/build-{uid}", output], check=True)
            receipt = output / "build.json"
            record = parse_json(receipt.read_bytes())
            if record["revision"] != revision or record["uid"] != uid:
                raise ValueError("wrong build revision or user")
            record["host"] = host_identity()
            record["job"] = dict(inputs, name=job, runner=env["RUNNER_ENVIRONMENT"],
                                 container=container, clean=True, network="none", writable_mounts=[])
            receipt.write_bytes(encode(record))
        finally:
            subprocess.run(["docker", "rm", "-fv", container], check=True)


def host_identity():
    machine = Path("/etc/machine-id").read_text().strip()
    if not re.fullmatch("[0-9a-f]{32}", machine) or not int(machine, 16):
        raise ValueError("missing machine identity")
    return hashlib.sha256(f"gilt-trial:{machine}".encode()).hexdigest()


def build(checkout, target, *, container=False):
    checkout, target = checkout.resolve(), target.absolute()
    if any(target.resolve().is_relative_to(root) for root in (ROOT, checkout)):
        raise ValueError("keep private builds outside both checkouts")
    host = None if container else host_identity()
    with tempfile.TemporaryDirectory() as directory:
        work = Path(directory).resolve()
        env = dict(PATH=os.environ["PATH"], HOME=str(work), TMPDIR=str(work),
                   LC_ALL="C", TZ="UTC", SOURCE_DATE_EPOCH="0", PYTHONDONTWRITEBYTECODE="1")
        if container:
            env.update(GIT_CONFIG_COUNT="1", GIT_CONFIG_KEY_0="safe.directory",
                       GIT_CONFIG_VALUE_0=str(checkout))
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


def check_inputs(inputs):
    patterns = dict(revision="[0-9a-f]{40}", repository=r"[\w.-]+/[\w.-]+",
                    image=IMAGE,
                    run="[1-9][0-9]*", attempt="[1-9][0-9]*")
    if not isinstance(inputs, dict) or inputs.keys() != patterns.keys():
        raise ValueError("incomplete or unexpected job inputs")
    for key, pattern in patterns.items():
        if not isinstance(inputs[key], str) or not re.fullmatch(pattern, inputs[key]):
            raise ValueError(f"invalid job {key}")


def check_jobs(records, expected):
    if expected is None:
        raise ValueError("missing expected job evidence")
    inputs = parse_json(expected.read_bytes())
    check_inputs(inputs)
    containers = set()
    for i, record in enumerate(records):
        job = record.get("job")
        if not isinstance(job, dict):
            raise ValueError(f"build {i + 1}: missing job evidence")
        container = job.get("container")
        if not isinstance(container, str) or not re.fullmatch("[0-9a-f]{64}", container):
            raise ValueError("invalid container identity")
        if container in containers:
            raise ValueError("reused container")
        containers.add(container)
        required = dict(inputs, name="primary" if i < 2 else "independent",
                        runner="github-hosted", container=container, clean=True,
                        network="none", writable_mounts=[])
        for key in sorted(job.keys() | required.keys()):
            if key not in job or key not in required or encode(job[key]) != encode(required[key]):
                raise ValueError(f"build {i + 1}: unexpected job evidence for {key}")
        if record["revision"] != inputs["revision"] or record["uid"] != 2001 + i:
            raise ValueError(f"build {i + 1}: unexpected revision or uid")


def compare(binary, source, builds, expected=None):
    metadata = Path(f"{binary}.json")
    files = binary, metadata, source
    report = dict(clean_rebuild="failed", independent_rebuild="pending", builds=[])
    try:
        if len(builds) not in (2, 3):
            raise ValueError("expected two local builds or three private builds")
        manifest = parse_json(metadata.read_bytes())
        hashes = {p.name: digest(p) for p in files}
        if len(hashes) != 3 or hashes[binary.name] == hashes[source.name]:
            raise ValueError("expected distinct binary, manifest and source files")
        report.update(sha256=hashes, revision=manifest["revision"], toolchain=manifest["toolchain"])
        for i, folder in enumerate(builds):
            if i == 2:
                report["independent_rebuild"] = "failed"
            for name in ("build.json", *(p.name for p in files)):
                path = folder / name
                if path.is_symlink() or not path.is_file() or path.stat().st_nlink != 1:
                    raise ValueError(f"build {i + 1}: missing or shared {name}")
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
                check_jobs(report["builds"], expected)
                if (manifest["archive_sha256"] != hashes[binary.name]
                        or not isinstance(manifest["inputs"], dict)
                        or set(manifest["inputs"]) != INPUTS
                        or not all(re.fullmatch("[0-9a-f]{64}", value)
                                   for value in manifest["inputs"].values())):
                    raise ValueError("unexpected binary digest or declared inputs")
                report.update(private_comparison="passed", independent_rebuild="pending")
    except (OSError, ValueError, TypeError, KeyError) as error:
        report["error"] = str(error)
    return report


def main():
    parser = argparse.ArgumentParser(description="Rebuild private unsigned gilt trials")
    commands = parser.add_subparsers(dest="action", required=True)
    commands.add_parser("job")
    commands.add_parser("container-build").add_argument("target", type=Path)
    make = commands.add_parser("build")
    make.add_argument("checkout", type=Path)
    make.add_argument("target", type=Path)
    check = commands.add_parser("compare")
    check.add_argument("binary", type=Path)
    check.add_argument("source", type=Path)
    check.add_argument("first", type=Path)
    check.add_argument("second", type=Path)
    check.add_argument("independent", type=Path, nargs="?")
    check.add_argument("--expect", type=Path)
    args = parser.parse_args()
    if args.action == "job":
        run_job()
    elif args.action == "container-build":
        build(ROOT, args.target, container=True)
    elif args.action == "build":
        build(args.checkout, args.target)
    else:
        builds = [args.first, args.second]
        if args.independent:
            builds.append(args.independent)
        report = compare(args.binary, args.source, builds, args.expect)
        print(encode(report).decode(), end="")
        return int(report.get("private_comparison") != "passed")


if __name__ == "__main__":
    try:
        raise SystemExit(main())
    except (ValueError, KeyError, OSError, subprocess.CalledProcessError) as error:
        raise SystemExit(f"trial reproduction: {error}")
