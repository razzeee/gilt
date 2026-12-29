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
from linux_manifest import ABSOLUTE_PATH, BOOTSTRAP_FILES, check_archive, digest, output, reject_path, runtime
from trial_stages import HOST


ROOT = Path(__file__).resolve().parents[1]
TOOLS = set("""
gilt gilt-driver compiler project scan rules tables pure elf lower baseline samples
response report projects imperative preview editor rebuild modular driver
""".split())
EXTRAS = {"LICENSE", "examples/transfer.gilt", "examples/transfer.contracts.json",
          "examples/eligibility.gilt"}
RUNTIME = {"runtime.c", "native_io.c", "native_strings.c", "native_strings.h"}
INPUTS = (EXTRAS | {"VERSION", "bootstrap/capabilities.json", "skills/gilt-standalone/SKILL.md"}
          | {f"src/{name}" for name in RUNTIME}
          | {f"bootstrap/{name}" for name in BOOTSTRAP_FILES if name not in RUNTIME})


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
    floor = max((item["glibc_min"] for item in requirements),
                key=lambda v: tuple(map(int, v.split("."))))
    return {
        "name": "gilt", "version": version, "host": HOST, "revision": revision,
        "route": "c", "inputs": inputs, "capabilities": data,
        "runtime": {"glibc_min": floor,
                    "libraries": sorted({lib for item in requirements for lib in item["libraries"]})},
        "toolchain": {tool: output(tool, "--version").splitlines()[0]
                      for tool in ("gcc", "as", "ld")}
                     | {"z3": output(env["GILT_Z3"], "--version")},
    }


def check_paths(path):
    data = path.read_bytes()
    for prefix in (os.fsencode(ROOT), os.fsencode(path.parent), b"/home/", b"/tmp/", b"/mnt/",
                   b"/root/", b"/Users/", b"/workspace/", b"/builds/"):
        offset = data.find(prefix)
        if offset >= 0:
            reject_path(path.name, data, "prefix", offset)
    for match in ABSOLUTE_PATH.finditer(data):
        start = match.start("path")
        if not re.match(rb"/(?:proc/self/(?:exe|fd(?:/%d)?)|dev/null|lib64/ld-linux-x86-64\.so\.2)"
                        rb"(?=\. |[^\w./-]|$)", data[start:]):
            reject_path(path.name, data, "absolute", start)


def pack(root, archive):
    files = TOOLS | EXTRAS | (set(BOOTSTRAP_FILES) - {"native_strings.c", "native_strings.h"})
    entries = {}
    with archive.open("xb") as raw, gzip.GzipFile(filename="", fileobj=raw, mode="wb", mtime=0) as gz:
        with tarfile.open(fileobj=gz, mode="w", format=tarfile.USTAR_FORMAT) as tar:
            for name in sorted(files | {"examples"}):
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
