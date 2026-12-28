import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import stat
import subprocess
import tomllib


def output(*args):
    return subprocess.check_output(args, text=True, env=dict(os.environ, LC_ALL="C")).strip()


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def runtime(binary, host):
    elf = output("readelf", "-h", "-d", "-V", "-W", binary)
    if host.startswith("x86_64-") and not re.search(r"Machine:\s+Advanced Micro Devices X86-64", elf):
        raise SystemExit(f"gilt: expected an x86-64 executable for {host}")
    versions = re.findall(r"Name: GLIBC_([\d.]+)\s+Flags: none", elf)
    if not versions:
        raise SystemExit("gilt: missing required glibc symbol versions")
    return {
        "libraries": sorted(re.findall(r"NEEDED.*?\[(.*?)\]", elf)),
        "glibc_min": max(versions, key=lambda v: tuple(map(int, v.split(".")))),
    }


def identity(archive, root):
    package = tomllib.loads(Path("Cargo.toml").read_text())["package"]
    host = re.search(r"^host: (\S+)", output("rustc", "-vV"), re.M)[1]
    name = f"gilt-{package['version']}-{host}"
    if package["name"] != "gilt" or archive.name != name + ".tar.gz" or root.name != name:
        raise SystemExit(f"{archive.name}: expected package {name}")
    expected = f"gilt {package['version']}"
    actual = output(root / "gilt", "--version")
    if actual != expected:
        raise SystemExit(f"gilt --version: expected {expected}, got {actual}")
    return {
        "name": package["name"],
        "version": package["version"],
        "host": host,
        "revision": output("git", "rev-parse", "HEAD"),
        "rustc": output("rustc", "--version"),
        "cargo": output("cargo", "--version"),
        "lock_sha256": digest(Path("Cargo.lock")),
        "cargo_features": package.get("features", {}).get("default", []),
        "runtime": runtime(root / "gilt", host),
        "prerequisites": {
            "prove": ["z3"],
            "native": ["gcc", "binutils", "libc development files"],
            "bootstrap": ["sh", "gcc", "binutils", "libc development files",
                          "GNU coreutils", "sed", "cmp", "z3"],
        },
        "archive_sha256": digest(archive),
    }


def inventory(root):
    entries = {}
    for path in sorted(root.rglob("*")):
        name = path.relative_to(root).as_posix()
        mode = path.lstat().st_mode
        entry = {"mode": stat.S_IMODE(mode)}
        if stat.S_ISDIR(mode):
            entry.update(type="directory", size=0)
        elif stat.S_ISREG(mode):
            entry.update(type="file", size=path.stat().st_size, sha256=digest(path))
        else:
            raise SystemExit(f"{name}: unexpected file type")
        entries[name] = entry
    return entries


def compare(name, expected, actual):
    for field in sorted(expected.keys() | actual.keys()):
        if field not in actual or field not in expected or actual[field] != expected[field]:
            raise SystemExit(f"{name}: {field} mismatch")


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("action", choices=["write", "check"])
    parser.add_argument("archive", type=Path)
    parser.add_argument("root", type=Path)
    args = parser.parse_args()
    path = Path(f"{args.archive}.json")
    entries = inventory(args.root)
    if args.action == "check":
        saved = json.loads(path.read_bytes())
        recorded = saved.pop("entries")
        for name in sorted(recorded.keys() | entries.keys()):
            if name not in entries:
                raise SystemExit(f"{name}: missing entry")
            if name not in recorded:
                raise SystemExit(f"{name}: unexpected entry")
            compare(name, recorded[name], entries[name])
    manifest = identity(args.archive, args.root)
    if args.action == "check":
        compare(path.name, saved, manifest)
    else:
        manifest["entries"] = entries
        path.write_text(json.dumps(manifest, indent=2, sort_keys=True) + "\n")


if __name__ == "__main__":
    main()
