import argparse
import ctypes
import hashlib
import json
import os
from pathlib import Path
import platform
import shutil
import subprocess
import tarfile
import tempfile


def rename_new(root, destination):
    at_fdcwd = -100
    rename_noreplace = 1
    libc = ctypes.CDLL(None, use_errno=True)
    if not hasattr(libc, "renameat2"):
        raise ValueError("installation requires glibc with renameat2 support")
    if libc.renameat2(at_fdcwd, os.fsencode(root), at_fdcwd, os.fsencode(destination),
                      rename_noreplace):
        error = ctypes.get_errno()
        raise OSError(error, os.strerror(error), destination)


def install(args, manifest):
    from linux_manifest import PACKAGE_FILES, check_archive, digest

    if (args.host != "x86_64-unknown-linux-gnu" or platform.system() != "Linux"
            or platform.machine() != "x86_64"):
        raise ValueError(f"incompatible host for {args.host}")
    libc, version = platform.libc_ver()
    minimum = manifest["runtime"]["glibc_min"]
    if libc != "glibc" or tuple(map(int, version.split("."))) < tuple(map(int, minimum.split("."))):
        raise ValueError(f"requires glibc {minimum} or newer, found {libc} {version}")
    name = f"gilt-{manifest['version']}-{args.host}"
    if args.archive.name != name + ".tar.gz":
        raise ValueError(f"expected archive {name}.tar.gz")
    destination = args.prefix / name
    info = args.prefix.stat()
    if (args.prefix.absolute() != args.prefix.resolve() or not args.prefix.is_dir()
            or info.st_uid != os.geteuid() or info.st_mode & 0o022):
        raise ValueError(f"{args.prefix}: expected a user-owned, unshared prefix without links")
    if os.path.lexists(destination):
        raise ValueError(f"{destination}: already exists")
    entries = manifest["entries"]
    expected = PACKAGE_FILES | {"bootstrap"}
    for path in entries.keys() - expected:
        raise ValueError(f"{path}: unexpected entry")
    for path in expected - entries.keys():
        raise ValueError(f"{path}: missing entry")
    required = args.archive.stat().st_size
    for path, entry in entries.items():
        mode = 0o755 if path in {"bootstrap", "bootstrap/gilt", "gilt"} else 0o644
        kind = "directory" if path == "bootstrap" else "file"
        if entry["type"] != kind or entry["mode"] != mode or entry["size"] < 0:
            raise ValueError(f"{path}: invalid type, permissions or size")
        required += entry["size"]
    if shutil.disk_usage(args.prefix).free < required:
        raise ValueError(f"{args.prefix}: insufficient space, need at least {required} bytes")
    with tempfile.TemporaryDirectory(dir=args.prefix) as work:
        archive = Path(work) / args.archive.name
        shutil.copyfile(args.archive, archive)
        if digest(archive) != manifest["archive_sha256"]:
            raise ValueError(f"{archive.name}: archive_sha256 mismatch")
        root = Path(work) / name
        check_archive(archive, root, entries)
        (root / "bootstrap").mkdir(parents=True)
        (root / "bootstrap").chmod(0o755)
        with tarfile.open(archive, "r:gz") as package:
            for member in package:
                if member.isdir():
                    continue
                path = member.name.split("/", 1)[1]
                target = root / path
                with package.extractfile(member) as source, target.open("xb") as output:
                    shutil.copyfileobj(source, output)
                target.chmod(entries[path]["mode"])
        result = subprocess.run([root / "gilt", "--version"], capture_output=True, text=True)
        if result.returncode or result.stdout.strip() != f"gilt {manifest['version']}":
            raise ValueError(f"gilt --version failed: {result.stderr or result.stdout}")
        rename_new(root, destination)
    print(destination / "gilt")


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("archive", type=Path)
    parser.add_argument("--allowed-signers", required=True, type=Path)
    parser.add_argument("--revision", required=True)
    parser.add_argument("--host", required=True)
    parser.add_argument("--prefix", type=Path, help="install under this existing user-owned directory")
    args = parser.parse_args()
    path = Path(f"{args.archive}.json")
    data = path.read_bytes()
    result = subprocess.run(
        ["ssh-keygen", "-Y", "verify", "-f", args.allowed_signers, "-I", "gilt",
         "-n", "gilt-release", "-s", f"{path}.sig"],
        input=data, stdout=subprocess.DEVNULL,
    )
    if result.returncode:
        raise SystemExit(f"{path}: publisher signature verification failed")
    manifest = json.loads(data)
    if not isinstance(manifest, dict) or manifest.get("name") != "gilt":
        raise SystemExit(f"{path}: expected a gilt manifest")
    if manifest.get("revision") != args.revision:
        raise SystemExit(f"{path}: revision mismatch, expected {args.revision}")
    if manifest.get("host") != args.host:
        raise SystemExit(f"{path}: host mismatch, expected {args.host}")
    with args.archive.open("rb") as stream:
        digest = hashlib.file_digest(stream, "sha256").hexdigest()
    if manifest.get("archive_sha256") != digest:
        raise SystemExit(f"{args.archive}: archive_sha256 mismatch")
    print(f"Verified {args.archive} for {args.host} at {args.revision}: {digest}")
    if args.prefix is not None:
        install(args, manifest)


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, TypeError, KeyError, tarfile.TarError) as error:
        raise SystemExit(f"gilt: {error}")
