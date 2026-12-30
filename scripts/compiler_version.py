import argparse
from pathlib import Path
import re
import tomllib


def read_version(root, *, require_reference=False):
    version = validate_version((root / "VERSION").read_bytes().decode("utf-8").removesuffix("\n"))
    if require_reference or (root / "Cargo.toml").exists() or (root / "Cargo.lock").exists():
        check_reference_metadata(root, version)
    return version


def validate_version(version):
    match = re.fullmatch(r"[1-9][0-9]{3}\.(?:[1-9]|1[0-2])\.(0|[1-9][0-9]{0,19})"
                         r"(?:-[a-z]+\.[1-9][0-9]*)?", version)
    if not match or int(match[1]) >= 2**64:
        raise ValueError("VERSION: expected YYYY.M.PATCH with optional -label.N starting at 1")
    return version


def reference_version(root):
    return read_version(root, require_reference=True)


def check_reference_metadata(root, version):
    package = tomllib.loads((root / "Cargo.toml").read_text())["package"]
    if package.get("name") != "gilt" or package.get("version") != version:
        raise ValueError(f"Cargo.toml: expected gilt version {version} from VERSION")
    lock = tomllib.loads((root / "Cargo.lock").read_text())
    versions = [p.get("version") for p in lock.get("package", [])
                if p.get("name") == "gilt" and "source" not in p]
    if versions != [version]:
        raise ValueError(f"Cargo.lock: expected gilt version {version} from VERSION")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description="Check and print the gilt compiler version")
    parser.add_argument("--reference", action="store_true", help="require Cargo.toml and Cargo.lock")
    args = parser.parse_args()
    try:
        print(read_version(Path.cwd(), require_reference=args.reference))
    except (OSError, ValueError, KeyError) as error:
        raise SystemExit(str(error))
