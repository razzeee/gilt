import argparse
import gzip
import json
import os
from pathlib import Path
import platform
import re
import shutil
import subprocess
import tarfile
import tempfile

import check_trial_capabilities as capabilities
from compiler_version import read_version
from linux_manifest import ABSOLUTE_PATH, check_archive, digest, output, reject_path, runtime
from trial_stages import HOST
from trial_inputs import EXTRAS, FILES, INPUTS, TOOLS, check_runtime, measured_runtime, toolchain


ROOT = Path(__file__).resolve().parents[1]


def runtime_fields(data, requirements):
    runtime = measured_runtime(requirements)
    check_runtime(runtime)
    return {"capabilities": data, "runtime": runtime}


def build(work, root):
    revision = output("git", "rev-parse", "HEAD")
    subprocess.run(["git", "diff", "--exit-code", "--quiet", revision, "--"], check=True)
    data = json.loads(capabilities.INVENTORY.read_bytes())
    capabilities.check(data)
    source = work / "source"
    inputs = {}
    for name in sorted(INPUTS):
        path = source / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(subprocess.check_output(["git", "show", f"{revision}:{name}"]))
        if path.read_bytes() != Path(name).read_bytes():
            raise ValueError(f"{name}: differs from revision")
        inputs[name] = digest(path)
    env = dict(PATH=os.environ["PATH"], LC_ALL="C", TZ="UTC", SOURCE_DATE_EPOCH="0",
               TMPDIR=str(work), GILT_Z3=os.environ.get("GILT_Z3", "z3"))
    subprocess.run(["sh", source / "bootstrap/gilt", "bootstrap", root],
                   cwd=source, env=env, check=True)
    shutil.copyfile(root / "gilt-driver", root / "gilt")
    (root / "examples").mkdir()
    for name in EXTRAS:
        shutil.copyfile(source / name, root / name)
    version = read_version(source)
    (root / "gilt").chmod(0o755)
    if output(root / "gilt", "--version") != f"gilt {version}":
        raise ValueError("gilt --version differs from VERSION")
    requirements = [runtime(root / name, HOST) for name in sorted(TOOLS)]
    return {
        "name": "gilt", "version": version, "host": HOST, "revision": revision,
        "route": "c", "inputs": inputs, **runtime_fields(data, requirements),
        "toolchain": toolchain(),
    }


def llvm_stdout_argument(data, start):
    load = start - 21
    if load < 0 or not data.startswith(bytes.fromhex("660f6f05"), load):
        return False
    prefix = load + 8 + int.from_bytes(data[load + 4:load + 8], "little", signed=True)
    if prefix < 0 or not data.startswith(b"-x ir - -o /proc", prefix):
        return False
    stack = int.from_bytes(data[start - 9:start - 5], "little")
    if stack > 0xffffffff - 26:
        return False
    return data.startswith(
        bytes.fromhex("488dbc24") + stack.to_bytes(4, "little") + bytes.fromhex("4889de48b8")
        + b"/self/fd" + bytes.fromhex("48898424") + (stack + 16).to_bytes(4, "little")
        + bytes.fromhex("66c78424") + (stack + 24).to_bytes(4, "little") + b"/1"
        + bytes.fromhex("c68424") + (stack + 26).to_bytes(4, "little") + b"\0"
        + bytes.fromhex("0f298424") + stack.to_bytes(4, "little"), load + 8)


def check_paths(path):
    data = path.read_bytes()
    for prefix in (os.fsencode(ROOT), os.fsencode(path.parent), b"/home/", b"/tmp/", b"/mnt/",
                   b"/root/", b"/Users/", b"/workspace/", b"/builds/"):
        offset = data.find(prefix)
        if offset >= 0:
            reject_path(path.name, data, "prefix", offset)
    for match in ABSOLUTE_PATH.finditer(data):
        start = match.start("path")
        if (path.name == "driver.gilt" and data.endswith(b'"-x ir - -o ', 0, start)
                and data.startswith(b'/proc/self/fd/1"', start)):
            continue
        if path.name == "driver" and llvm_stdout_argument(data, start):
            continue
        if not re.match(rb"/(?:proc/self/(?:exe|fd(?:/%d)?)|dev/null|lib64/ld-linux-x86-64\.so\.2)"
                        rb"(?=\. |[^\w./-]|$)", data[start:]):
            reject_path(path.name, data, "absolute", start)


def pack(root, archive):
    entries = {}
    with archive.open("xb") as raw, gzip.GzipFile(filename="", fileobj=raw, mode="wb", mtime=0) as gz:
        with tarfile.open(fileobj=gz, mode="w", format=tarfile.USTAR_FORMAT) as tar:
            for name in sorted(FILES | {"examples"}):
                path = root / name
                member = tarfile.TarInfo(f"{root.name}/{name}")
                member.mode = 0o755 if name in TOOLS or name == "examples" else 0o644
                if name == "examples":
                    member.type = tarfile.DIRTYPE
                    tar.addfile(member)
                    entries[name] = dict(type="directory", mode=member.mode, size=0)
                else:
                    check_paths(path)
                    member.size = path.stat().st_size
                    with path.open("rb") as stream:
                        tar.addfile(member, stream)
                    entries[name] = dict(type="file", mode=member.mode, size=member.size,
                                         sha256=digest(path))
    check_archive(archive, root, entries)
    return entries


def encode(manifest):
    return (json.dumps(manifest, sort_keys=True, indent=2) + "\n").encode()


def verify(archive, manifest):
    root = archive.with_suffix("").with_suffix("")
    check_archive(archive, root, manifest["entries"])
    if digest(archive) != manifest["archive_sha256"]:
        raise ValueError(f"{archive.name}: differs from independent C build")
    if Path(f"{archive}.json").read_bytes() != encode(manifest):
        raise ValueError("manifest differs from independent C build")


def main():
    parser = argparse.ArgumentParser(description="Build or independently rebuild a private C trial")
    parser.add_argument("action", choices=["write", "check"])
    parser.add_argument("directory", type=Path)
    args = parser.parse_args()
    target = args.directory.absolute()
    os.chdir(ROOT)
    if ROOT in target.resolve().parents or target.resolve() == ROOT:
        raise ValueError("keep private archives outside the checkout")
    if platform.system() != "Linux" or platform.machine() != "x86_64":
        raise ValueError(f"expected {HOST}")
    with tempfile.TemporaryDirectory() as temporary:
        work = Path(temporary)
        root = work / f"gilt-{read_version(ROOT)}-{HOST}"
        manifest = build(work, root)
        archive = work / f"{root.name}.tar.gz"
        manifest["entries"] = pack(root, archive)
        manifest["archive_sha256"] = digest(archive)
        metadata = work / f"{archive.name}.json"
        metadata.write_bytes(encode(manifest))
        check_paths(metadata)
        if args.action == "write":
            target.mkdir(mode=0o700)
            for path in (archive, metadata):
                shutil.copyfile(path, target / path.name)
        else:
            verify(target / archive.name, manifest)
        print(manifest["archive_sha256"], archive.name)


if __name__ == "__main__":
    try:
        main()
    except (ValueError, OSError, subprocess.CalledProcessError, tarfile.TarError) as error:
        raise SystemExit(f"trial: {error}")
