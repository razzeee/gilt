import argparse
import hashlib
import os
from pathlib import Path
import re
import shutil
import stat
import subprocess
import tarfile
import tempfile
import tomllib

import linux_manifest
import linux_notices
from compiler_version import reference_version
from linux_manifest import digest, output


HOST = "x86_64-unknown-linux-gnu"
COMPILER = Path(__file__).with_name("compiler-sources.txt")
REQUIRED = {
    "VERSION", "Cargo.toml", "Cargo.lock", "build.rs", "LICENSE", "skills/gilt/SKILL.md",
    "examples/unions.gilt", "scripts/package-linux.sh", "scripts/verify_linux.py",
    "scripts/linux_manifest.py", "scripts/linux_notices.py", "scripts/compiler_version.py",
}


def clean(revision):
    if output("git", "rev-parse", "HEAD") != revision:
        raise ValueError("revision mismatch")
    if output("git", "status", "--porcelain", "--untracked-files=all"):
        raise ValueError("expected a clean checkout")


def project(root, revision):
    expected = set(COMPILER.read_text().splitlines()) | REQUIRED | linux_notices.project_notices().keys()
    if any(not re.fullmatch(r"[\w.-]+(?:/[\w.-]+)*", name) or ".." in Path(name).parts
           for name in expected):
        raise ValueError("invalid source list")
    tree = subprocess.check_output(["git", "ls-tree", "-rz", revision])
    found = set()
    for row in tree.split(b"\0")[:-1]:
        info, name = row.decode().split("\t", 1)
        if name not in expected:
            if name.startswith(("src/", "bootstrap/")):
                raise ValueError(f"{name}: unexpected compiler input")
            continue
        mode, kind, oid = info.split()
        if mode not in ("100644", "100755") or kind != "blob":
            raise ValueError(f"{name}: expected regular source")
        data = subprocess.check_output(["git", "cat-file", "blob", oid])
        if not stat.S_ISREG(Path(name).lstat().st_mode) or Path(name).read_bytes() != data:
            raise ValueError(f"{name}: differs from committed bytes")
        dest = root / name
        dest.parent.mkdir(parents=True, exist_ok=True)
        dest.write_bytes(data)
        dest.chmod(int(mode[-3:], 8))
        found.add(name)
    if expected - found:
        raise ValueError(f"{min(expected - found)}: missing source")


def package(archive, manifest, root):
    version = reference_version(root)
    name = f"gilt-{version}-{HOST}"
    if archive.name != name + ".tar.gz" or f"host: {HOST}" not in output("rustc", "-vV").splitlines():
        raise ValueError(f"expected {name}.tar.gz on {HOST}")
    entries = manifest["entries"]
    if set(entries) != linux_manifest.PACKAGE_FILES | {"bootstrap"}:
        raise ValueError("unexpected package inventory")
    linux_manifest.check_archive(archive, Path(name), entries)
    unpacked = root.parent / name
    unpacked.mkdir()
    (unpacked / "bootstrap").mkdir()
    with tarfile.open(archive, "r:gz") as tar:
        for path in linux_manifest.PACKAGE_FILES:
            with tar.extractfile(f"{name}/{path}") as source, (unpacked / path).open("xb") as dest:
                shutil.copyfileobj(source, dest)
            (unpacked / path).chmod(0o755 if path in ("bootstrap/gilt", "gilt") else 0o644)
    expected = linux_manifest.manifest_fields(archive, unpacked)
    linux_manifest.compare("manifest", expected | {"entries": linux_manifest.inventory(unpacked, False)},
                           manifest)
    if expected["cargo_features"]:
        raise ValueError("only the default compiler without optional features is supported")
    for path, entry in entries.items():
        if path in ("bootstrap", "gilt", "licenses.txt", linux_notices.RUST_NOTICE):
            continue
        source = root / ("examples/unions.gilt" if path == "unions.gilt" else path)
        if not source.exists():
            source = root / "src" / source.name
        if digest(source) != entry["sha256"]:
            raise ValueError(f"{path}: packaged source mismatch")
    runtime = Path(output("rustc", "--print", "sysroot")) / "share/doc/rust" / linux_notices.RUST_NOTICE
    notices = linux_notices.check_archive(archive, runtime.read_bytes())
    (root / "licenses.txt").write_bytes(linux_notices.encode(notices))
    (root / runtime.name).write_bytes(runtime.read_bytes())
    return expected


def files(root):
    for path in sorted(root.rglob("*")):
        mode = path.lstat().st_mode
        if (path.name in {".git", ".hg", ".svn", ".cargo-ok", "__pycache__"}
                or not (stat.S_ISDIR(mode) or stat.S_ISREG(mode))):
            raise ValueError(f"{path}: unexpected path or file type")
        if stat.S_ISREG(mode):
            yield path.relative_to(root).as_posix(), path


def verify_vendor(root):
    crates = root / "crates"
    locked = {}
    for dep in tomllib.loads((root / "Cargo.lock").read_text())["package"]:
        if dep["name"] == "gilt" and "source" not in dep:
            continue
        key = f"{dep['name']}-{dep['version']}"
        if (dep["source"] != "registry+https://github.com/rust-lang/crates.io-index"
                or key in locked or not re.fullmatch("[0-9a-f]{64}", dep["checksum"])):
            raise ValueError(f"{key}: unsupported dependency")
        locked[key] = dep
    actual = {path.name for path in crates.iterdir()}
    if actual != locked.keys():
        raise ValueError(f"vendor inventory mismatch: {sorted(actual ^ locked.keys())}")
    dependencies = {}
    for key, dep in sorted(locked.items()):
        directory = crates / key
        if not stat.S_ISDIR(directory.lstat().st_mode):
            raise ValueError(f"{key}: expected directory")
        paths = dict(files(directory))
        checksum = paths.pop(".cargo-checksum.json")
        record = linux_notices.strict_json(checksum.read_bytes())
        if record["package"] != dep["checksum"] or paths.keys() != record["files"].keys():
            raise ValueError(f"{key}: crate checksum or file list mismatch")
        for name, path in paths.items():
            if digest(path) != record["files"][name]:
                raise ValueError(f"{key}/{name}: changed file")
        package = tomllib.loads(paths["Cargo.toml"].read_text())["package"]
        if any(package[field] != dep[field] for field in ("name", "version")):
            raise ValueError(f"{key}: name or version mismatch")
        grants = sorted(name for name in paths if name.upper().startswith(("LICENSE", "COPYING"))
                        and paths[name].read_bytes().strip())
        dependencies[key] = {"license": package["license"], "grants": grants,
                             "checksum": dep["checksum"]}
        if ".cargo_vcs_info.json" in paths:
            paths[".cargo_vcs_info.json"].unlink()
            del record["files"][".cargo_vcs_info.json"]
            checksum.write_bytes(linux_notices.encode(record))
    return dependencies


def registry_prefix():
    metadata = linux_notices.strict_json(output("cargo", "metadata", "--locked", "--offline",
                                                "--format-version", "1"))
    registries = {Path(p["manifest_path"]).parents[1].name for p in metadata["packages"]
                  if p["source"]}
    if not registries:
        return None
    if len(registries) != 1 or not re.fullmatch(r"index\.crates\.io-[0-9a-f]{16}", min(registries)):
        raise ValueError("expected one crates.io registry")
    return f"/cargo/registry/src/{registries.pop()}"


def vendor(root):
    (root / "crates").mkdir()
    subprocess.run(["cargo", "vendor", "--locked", "--offline", "--versioned-dirs", "crates"],
                   cwd=root, stdout=subprocess.DEVNULL, check=True)
    dependencies = verify_vendor(root)
    notices = linux_notices.strict_json((root / "licenses.txt").read_bytes())
    for dep in notices["linked"] + notices["build_only"]:
        key = f"{dep['name']}-{dep['version']}"
        if dependencies[key]["license"] != dep["license"] or not dependencies[key]["grants"]:
            raise ValueError(f"{key}: dependency grant mismatch")
        for name, text in dep["notices"].items():
            if (root / "crates" / key / name).read_text() != text:
                raise ValueError(f"{key}/{name}: notice mismatch")
    config = root / ".cargo/config.toml"
    config.parent.mkdir()
    config.write_text('[source.crates-io]\nreplace-with = "vendored"\n'
                      '[source.vendored]\ndirectory = "crates"\n')
    subprocess.run(["cargo", "metadata", "--locked", "--offline", "--format-version", "1"],
                   cwd=root, stdout=subprocess.DEVNULL, check=True)
    return dependencies


def inventory(root):
    if not stat.S_ISDIR(root.lstat().st_mode):
        raise ValueError(f"{root}: expected directory")
    if stat.S_IMODE(root.stat().st_mode) != 0o755:
        raise ValueError(f"{root}: expected mode 0755")
    entries = {}
    private = re.compile(rb"/(?:home|Users|mnt|root|workspace|builds)/[\w.-]+/")
    local = [os.fsencode(path) + b"/" for path in (Path.cwd(), Path.home(), root.resolve())
             if path != Path("/")]
    for name, path in files(root):
        data = path.read_bytes()
        if private.search(data) or any(prefix in data for prefix in local):
            raise ValueError(f"{name}: private path")
        entries[name] = {"mode": stat.S_IMODE(path.stat().st_mode),
                         "sha256": hashlib.sha256(data).hexdigest()}
    for path in root.rglob("*"):
        if path.is_dir():
            entries[path.relative_to(root).as_posix()] = {"mode": stat.S_IMODE(path.stat().st_mode)}
    return entries


def rebuild(root, archive, raw, manifest):
    report = linux_notices.strict_json((root / "SOURCE.json").read_bytes())
    if report["manifest_sha256"] != hashlib.sha256(raw).hexdigest():
        raise ValueError("manifest_sha256 mismatch")
    if digest(archive) != manifest["archive_sha256"]:
        raise ValueError("archive_sha256 mismatch")
    linux_manifest.check_archive(archive, Path(archive.name.removesuffix(".tar.gz")), manifest["entries"])
    actual = inventory(root)
    del actual["SOURCE.json"]
    linux_manifest.compare("staged source", report["files"], actual)
    root = root.resolve()
    expected = manifest["entries"]["gilt"]["sha256"]
    with tempfile.TemporaryDirectory() as directory:
        work = Path(directory).resolve()
        flags = [f"--remap-path-prefix={root}=/gilt", f"--remap-path-prefix={work}=/build"]
        if report["registry_prefix"]:
            flags.append(f"--remap-path-prefix={root}/crates={report['registry_prefix']}")
        env = dict(os.environ, LC_ALL="C", TZ="UTC", SOURCE_DATE_EPOCH="0",
                   CARGO_HOME=str(work / "cargo"), CARGO_TARGET_DIR=str(work / "target"),
                   CARGO_ENCODED_RUSTFLAGS="\x1f".join(flags))
        subprocess.run(["cargo", "build", "--locked", "--offline", "--release", "--bin", "gilt",
                        "--target", HOST], cwd=root, env=env, check=True)
        binary = work / "target" / HOST / "release/gilt"
        found = digest(binary)
        if found != expected:
            raise ValueError(f"rebuilt gilt sha256: expected {expected}, got {found}")
        if output(binary, "--version") != f"gilt {manifest['version']}":
            raise ValueError("rebuilt gilt version mismatch")
        subprocess.run([binary, "samples", "examples/unions.gilt"], cwd=root, env=env, check=True)
        print(f"rebuilt gilt sha256: {found}")


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("archive", type=Path)
    parser.add_argument("destination", type=Path)
    actions = parser.add_mutually_exclusive_group()
    actions.add_argument("--check", action="store_true", help="compare an existing stage with fresh inputs")
    actions.add_argument("--rebuild", action="store_true", help="rebuild a trusted stage offline and compare gilt")
    args = parser.parse_args()
    os.umask(0o022)
    os.environ["CARGO_NET_OFFLINE"] = "true"
    archive = args.archive
    sidecar = Path(f"{archive}.json")
    for path in (archive, sidecar):
        if not stat.S_ISREG(path.lstat().st_mode):
            raise ValueError(f"{path}: expected regular file")
    raw = sidecar.read_bytes()
    manifest = linux_notices.strict_json(raw)
    if args.rebuild:
        rebuild(args.destination, archive, raw, manifest)
        return
    revision = manifest["revision"]
    clean(revision)
    if not args.check and os.path.lexists(args.destination):
        raise ValueError("destination exists")
    if Path.cwd() in args.destination.resolve().parents:
        raise ValueError("use a destination outside the checkout")
    with tempfile.TemporaryDirectory(dir=args.destination.parent) as work:
        Path(work).chmod(0o700)
        root = Path(work) / "source"
        root.mkdir()
        root.chmod(0o755)
        os.environ["CARGO_TARGET_DIR"] = str(Path(work).resolve() / "target")
        project(root, revision)
        report = package(archive, manifest, root)
        report["registry_prefix"] = registry_prefix()
        report["dependencies"] = vendor(root)
        report.update(revision=revision, manifest_sha256=hashlib.sha256(raw).hexdigest(),
                      files=inventory(root))
        (root / "SOURCE.json").write_bytes(linux_notices.encode(report))
        clean(revision)
        if raw != sidecar.read_bytes() or digest(archive) != report["archive_sha256"]:
            raise ValueError("package changed during staging")
        if args.check:
            actual = inventory(args.destination)
            expected = inventory(root)
            for name in sorted(expected.keys() | actual.keys(), key=lambda key: key == "SOURCE.json"):
                if expected.get(name) != actual.get(name):
                    raise ValueError(f"{name}: staged source mismatch")
        else:
            root.rename(args.destination)


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, TypeError, KeyError, AttributeError, subprocess.CalledProcessError,
            tarfile.TarError) as error:
        raise SystemExit(f"stage source: {error}")
