import argparse
import ctypes
import hashlib
import json
import os
from pathlib import Path
import platform
import re
import shlex
import shutil
import stat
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


def check_version(compiler, version, **options):
    result = subprocess.run([compiler, "--version"], capture_output=True, text=True, **options)
    if result.returncode or result.stdout.strip() != f"gilt {version}":
        raise ValueError(f"gilt --version failed: {result.stderr or result.stdout}")


def launcher(destination, digest):
    return f"""#!/bin/sh
set -e
cache() {{
    if [ -d "$1" ]; then
        dir="$1/gilt-{digest}"
        [ ! -L "$dir" ] || exit 1
        /bin/mkdir -p -m 700 -- "$dir"
        printf '%s' "$dir"
    fi
}}
GILT_NATIVE_CACHE=$(cache "${{GILT_NATIVE_CACHE:-}}")
GILT_PROOF_CACHE=$(cache "${{GILT_PROOF_CACHE:-}}")
exec {shlex.quote(str(destination.absolute() / "gilt"))} "$@"
""".encode()


def check_installed(destination, entries, runner, script, standalone=False):
    from linux_manifest import digest

    if destination.is_symlink() or not destination.is_dir():
        raise ValueError(f"{destination}: expected installed directory")
    for name, entry in sorted(entries.items()):
        path = destination / name
        info = path.lstat()
        mode = info.st_mode
        kind = stat.S_ISDIR if entry["type"] == "directory" else stat.S_ISREG
        if (not kind(mode) or stat.S_IMODE(mode) != entry["mode"]
                or (stat.S_ISREG(mode) and ((standalone and info.st_nlink != 1) or digest(path) != entry["sha256"]))):
            raise ValueError(f"{path}: installed entry changed")
    directories = [destination / name for name, entry in entries.items()
                   if entry["type"] == "directory"]
    for directory in [destination, *directories]:
        for path in directory.iterdir():
            if path == runner and path.lstat().st_mode == (stat.S_IFREG | 0o700):
                if (not standalone or path.lstat().st_nlink == 1) and path.read_bytes() == script:
                    continue
            if path.relative_to(destination).as_posix() not in entries:
                raise ValueError(f"{path}: unexpected installed entry")


def manage(args, manifest, destination, standalone):
    import fcntl

    active = args.prefix / "gilt"
    runner = destination / ".gilt-run"
    target = runner.relative_to(args.prefix)
    script = launcher(destination, manifest["archive_sha256"])
    fd = os.open(args.prefix, os.O_DIRECTORY)
    try:
        fcntl.flock(fd, fcntl.LOCK_EX)
        switching = os.path.lexists(active)
        if switching:
            if not active.is_symlink() or not re.fullmatch(
                r"gilt-[\w.+-]+-x86_64-unknown-linux-gnu/\.gilt-run", os.readlink(active)
            ):
                raise ValueError(f"{active}: unrelated entry")
            if args.remove and active.readlink() == target:
                raise ValueError(f"{destination}: cannot remove active version")
        check_installed(destination, manifest["entries"], runner, script, standalone)
        with tempfile.TemporaryDirectory(dir=args.prefix) as work:
            if args.remove:
                destination.rename(Path(work) / destination.name)
                return
            staged = Path(work).resolve() / runner.name
            staged.write_bytes(script)
            staged.chmod(0o700)
            sample = Path("examples/transfer.gilt" if standalone else "unions.gilt")
            shutil.copyfile(destination / sample, staged.parent / sample.name)
            env = {"HOME": staged.parent, "TMPDIR": staged.parent, "PATH": os.defpath, "LC_ALL": "C"}
            check_version(staged, manifest["version"], cwd=work, env=env)
            result = subprocess.run([staged, "samples", sample.name], cwd=work, env=env,
                                    capture_output=True, text=True)
            passed = (result.stdout.strip() == "examples passed: 7" if standalone
                      else re.search(r"\b1 tests passed\b", result.stdout))
            if result.returncode or not passed:
                raise ValueError(f"gilt samples failed: {result.stderr or result.stdout}")
            if not os.path.lexists(runner):
                rename_new(staged, runner)
            link = Path(work) / "gilt"
            link.symlink_to(target)
            if switching:
                link.replace(active)
            else:
                rename_new(link, active)
            print(active)
    finally:
        os.close(fd)


def build_trial(root):
    env = {"HOME": root.parent, "TMPDIR": root.parent, "PATH": os.environ.get("PATH", os.defpath),
           "LC_ALL": "C"}
    result = subprocess.run(["./bootstrap/gilt", "bootstrap", "stage"], cwd=root, env=env)
    if result.returncode:
        raise ValueError("trial bootstrap failed")
    if os.path.lexists(root / "stage/gilt"):
        raise ValueError("unexpected installed shell in trial stage")
    driver = Path("stage/gilt-driver")
    result = subprocess.run([driver, "samples", "unions.gilt"], cwd=root, env=env,
                            capture_output=True, text=True)
    if result.returncode or result.stdout.strip() != "examples passed: 1":
        raise ValueError(f"trial sample failed: {result.stderr or result.stdout}")
    return driver


def install(args, manifest, *, standalone=False):
    from linux_manifest import PACKAGE_FILES, check_archive, digest

    if (args.host != "x86_64-unknown-linux-gnu" or platform.system() != "Linux"
            or platform.machine() != "x86_64"):
        raise ValueError(f"incompatible host for {args.host}")
    if standalone:
        from trial_inputs import check_runtime

        check_runtime(manifest["runtime"])
    libc, version = platform.libc_ver()
    minimum = manifest["runtime"]["glibc_min"]
    if libc != "glibc" or tuple(map(int, version.split("."))) < tuple(map(int, minimum.split("."))):
        raise ValueError(f"requires glibc {minimum} or newer, found {libc} {version}")
    name = f"gilt-{manifest['version']}-{args.host}"
    if not re.fullmatch(r"[\w.+-]+", manifest["version"]):
        raise ValueError("invalid version")
    if args.archive.name != name + ".tar.gz":
        raise ValueError(f"expected archive {name}.tar.gz")
    destination = args.prefix / ("trial-" + name if args.trial else name)
    info = args.prefix.stat()
    if standalone and info.st_mode & 0o077:
        raise ValueError(f"{args.prefix}: expected a private prefix with mode 0700")
    if (args.prefix.absolute() != args.prefix.resolve() or not args.prefix.is_dir()
            or info.st_uid != os.geteuid() or info.st_mode & 0o022):
        raise ValueError(f"{args.prefix}: expected a user-owned, unshared prefix without links")
    if not (args.activate or args.remove) and os.path.lexists(destination):
        raise ValueError(f"{destination}: already exists")
    entries = manifest["entries"]
    if standalone:
        from package_trial import FILES, TOOLS

        directory, files, tools = "examples", FILES, TOOLS
    else:
        directory, files, tools = "bootstrap", PACKAGE_FILES, {"bootstrap/gilt", "gilt"}
    expected = files | {directory}
    for path in entries.keys() - expected:
        raise ValueError(f"{path}: unexpected entry")
    for path in expected - entries.keys():
        raise ValueError(f"{path}: missing entry")
    required = args.archive.stat().st_size
    for path, entry in entries.items():
        mode = 0o755 if path in tools or path == directory else 0o644
        kind = "directory" if path == directory else "file"
        if entry["type"] != kind or entry["mode"] != mode or entry["size"] < 0:
            raise ValueError(f"{path}: invalid type, permissions or size")
        required += entry["size"]
    if args.activate or args.remove:
        return manage(args, manifest, destination, standalone)
    if shutil.disk_usage(args.prefix).free < required:
        raise ValueError(f"{args.prefix}: insufficient space, need at least {required} bytes")
    with tempfile.TemporaryDirectory(dir=args.prefix) as work:
        archive = Path(work) / args.archive.name
        shutil.copyfile(args.archive, archive)
        if digest(archive) != manifest["archive_sha256"]:
            raise ValueError(f"{archive.name}: archive_sha256 mismatch")
        root = Path(work).resolve() / name
        check_archive(archive, root, entries)
        (root / directory).mkdir(parents=True)
        (root / directory).chmod(0o755)
        with tarfile.open(archive, "r:gz") as package:
            for member in package:
                if member.isdir():
                    continue
                path = member.name.split("/", 1)[1]
                target = root / path
                with package.extractfile(member) as source, target.open("xb") as output:
                    shutil.copyfileobj(source, output)
                target.chmod(entries[path]["mode"])
        if not standalone:
            check_version(root / "gilt", manifest["version"])
        executable = build_trial(root) if args.trial else "gilt"
        rename_new(root, destination)
    print(destination / executable)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("archive", type=Path)
    parser.add_argument("--allowed-signers", required=True, type=Path)
    parser.add_argument("--revision", required=True)
    parser.add_argument("--host", required=True)
    parser.add_argument("--prefix", type=Path, help="install under this existing user-owned directory")
    actions = parser.add_mutually_exclusive_group()
    actions.add_argument("--trial", action="store_true", help="build a separate standalone compiler")
    actions.add_argument("--activate", action="store_true", help="select an installed version")
    actions.add_argument("--remove", action="store_true", help="remove an inactive version")
    args = parser.parse_args()
    if (args.trial or args.activate or args.remove) and args.prefix is None:
        parser.error("--trial, --activate and --remove require --prefix")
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
