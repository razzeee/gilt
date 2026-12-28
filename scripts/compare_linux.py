import argparse
import filecmp
import hashlib
from itertools import zip_longest
import json
from pathlib import Path
import tarfile

from linux_manifest import compare, digest


def explain_difference(first, second):
    with tarfile.open(first, "r:gz") as left, tarfile.open(second, "r:gz") as right:
        for a, b in zip_longest(left, right):
            if a is None:
                raise SystemExit(f"{b.name}: unexpected entry")
            if b is None:
                raise SystemExit(f"{a.name}: missing entry")
            if a.name != b.name:
                raise SystemExit(f"{a.name}: expected here, found {b.name}")
            expected, actual = a.get_info(), b.get_info()
            del expected["chksum"], actual["chksum"]
            compare(a.name, expected, actual)
            if a.isfile():
                with left.extractfile(a) as x, right.extractfile(b) as y:
                    if hashlib.file_digest(x, "sha256").digest() != hashlib.file_digest(y, "sha256").digest():
                        raise SystemExit(f"{a.name}: content mismatch")
    raise SystemExit("Archive bytes differ despite matching entries")


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("first", type=Path)
    parser.add_argument("second", type=Path)
    parser.add_argument("--attestations", type=Path, nargs=2)
    args = parser.parse_args()
    if args.attestations:
        status = "match" if filecmp.cmp(*args.attestations, shallow=False) else "differ"
        print(f"External attestations {status} (bytes only)")
    if not filecmp.cmp(args.first, args.second, shallow=False):
        explain_difference(args.first, args.second)
    first = Path(f"{args.first}.json")
    second = Path(f"{args.second}.json")
    manifest = json.loads(first.read_bytes())
    compare("manifest", manifest, json.loads(second.read_bytes()))
    if not filecmp.cmp(first, second, shallow=False):
        raise SystemExit("Manifest bytes differ")
    if manifest["archive_sha256"] != digest(args.first):
        raise SystemExit("Manifest digest does not match archive")
    print(f"Unsigned archives and manifests match for {manifest['revision']}: "
          f"sha256:{manifest['archive_sha256']}")


if __name__ == "__main__":
    main()
