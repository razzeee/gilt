from pathlib import Path
import re
import tomllib


def read_version(root):
    return validate_version((root / "VERSION").read_bytes().decode("utf-8").removesuffix("\n"))


def validate_version(version):
    match = re.fullmatch(r"[1-9][0-9]{3}\.(?:[1-9]|1[0-2])\.(0|[1-9][0-9]{0,19})"
                         r"(?:-[a-z]+\.[1-9][0-9]*)?", version)
    if not match or int(match[1]) >= 2**64:
        raise ValueError("VERSION: expected YYYY.M.PATCH with optional -label.N starting at 1")
    return version


def reference_version(root):
    version = read_version(root)
    package = tomllib.loads((root / "Cargo.toml").read_text())["package"]
    if package.get("name") != "gilt" or package.get("version") != version:
        raise ValueError(f"Cargo.toml: expected gilt version {version} from VERSION")
    lock = tomllib.loads((root / "Cargo.lock").read_text())
    versions = [p.get("version") for p in lock.get("package", [])
                if p.get("name") == "gilt" and "source" not in p]
    if versions != [version]:
        raise ValueError(f"Cargo.lock: expected gilt version {version} from VERSION")
    return version


if __name__ == "__main__":
    try:
        print(reference_version(Path.cwd()))
    except (OSError, ValueError, KeyError) as error:
        raise SystemExit(str(error))
