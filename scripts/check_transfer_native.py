"""Check a production runtime v2 transfer library against worked examples."""

import argparse
import ctypes
import hashlib
import json
import platform
import re
import sys
import tempfile
from pathlib import Path


MAX = 18446744073709551615
CASES = (
    ((100, 20, 30, 1), (70, 50, 1)),
    ((70, 50, 30, 0), (70, 50, 0)),
    ((100, 20, 0, 1), (100, 20, 0)),
    ((9, 20, 10, 1), (9, 20, 0)),
    ((10, MAX, 1, 1), (10, MAX, 0)),
    ((10, MAX - 3, 3, 1), (7, MAX, 1)),
    ((10, MAX - 3, 4, 1), (10, MAX - 3, 0)),
    ((MAX, 0, MAX, 1), (0, MAX, 1)),
    ((MAX, 1, MAX, 1), (MAX, 1, 0)),
)
ENTRY = {"symbol": "gilt_v2_transfer", "input_words": 4, "output_words": 3}
ABI = "x86_64-linux-sysv-gilt-v2"


def check(path, evidence):
    if sys.platform != "linux" or platform.machine() != "x86_64":
        raise ValueError("runtime v2 requires Linux x86-64")
    data = path.read_bytes()
    digest = hashlib.sha256(data).hexdigest()
    evidence["artifact_sha256"] = digest
    build = json.loads(path.with_name("build.json").read_bytes())
    library = build["artifacts"][0]
    if (
        build["target"] != "native"
        or library["target"] != "native"
        or library["backend"] != "c"
        or library["abi"] != ABI
        or library["path"] != path.name
        or library["sha256"] != digest
        or ENTRY not in library["entry_points"]
        or not re.fullmatch("[0-9a-f]{64}", build["compiler_sha256"])
        or not re.fullmatch("[0-9a-f]{64}", build["source_sha256"])
    ):
        raise ValueError("build.json does not match the native transfer library")
    for key in ("compiler", "compiler_sha256", "source_sha256"):
        evidence[key] = build[key]

    with tempfile.TemporaryDirectory() as directory:
        snapshot = Path(directory) / "libprogram.so"
        snapshot.write_bytes(data)
        lib = ctypes.CDLL(str(snapshot))
    if lib.gilt_abi_version() != 2:
        raise ValueError("expected gilt ABI version 2")
    transfer = lib.gilt_v2_transfer
    word = ctypes.c_uint64
    transfer.argtypes = [ctypes.POINTER(word), ctypes.c_size_t] * 2
    transfer.restype = ctypes.c_int32
    for inputs, expected in CASES:
        output = (word * 3)(*([0xAAAAAAAAAAAAAAAA] * 3))
        status = transfer((word * 4)(*inputs), 4, output, 3)
        evidence["cases_checked"] += 1
        if status or tuple(output) != expected:
            evidence.update(
                execution="failed",
                input=inputs,
                expected=expected,
                actual=tuple(output) if not status else None,
                status=status,
            )
            return 1
    evidence["execution"] = "passed"
    return 0


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("artifact", type=Path)
    path = parser.parse_args().artifact
    evidence = {
        "target": "native",
        "backend": "c",
        "abi": ABI,
        "artifact": str(path),
        "entry_point": ENTRY["symbol"],
        "standalone": "unsupported",
        "coverage": "sampled",
        "cases_checked": 0,
        "cases_total": len(CASES),
        "execution": "not-run",
        "translation_validation": "not-run",
        "source_proof": "not-run",
        "replay": "not-run",
        "checker_sha256": hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),
        "trusted": ["build.json provenance", "Python ctypes", "host loader", "worked examples"],
    }
    try:
        code = check(path, evidence)
    except (OSError, ValueError, KeyError, IndexError, TypeError, AttributeError) as error:
        evidence["error"] = str(error)
        code = 2
    print(json.dumps(evidence))
    return code


if __name__ == "__main__":
    sys.exit(main())
