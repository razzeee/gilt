import argparse
import json
from pathlib import Path


def check(rows):
    valid = ("base", "debit-refactor", "credit-refactor", "combined-refactor")
    faults = ("rare-authorization-bypass", "rare-missing-debit", "rare-intermediate-overflow")
    expected = {
        (i, method, case): method == "tests-and-baseline" or case in valid
        for i in range(3)
        for method in ("tests-and-baseline", "cold-proof", "session-proof")
        for case in valid + faults
    }
    for row in rows:
        key = row["round"], row["method"], row["case"]
        if type(row["round"]) is not int or key not in expected:
            raise ValueError(f"Unexpected or duplicate workflow result: {key}")
        accepted = expected.pop(key)
        if row.get("accepted") is not accepted:
            raise ValueError(f"{key}: expected accepted={accepted}, got {row.get('accepted')}")
    if expected:
        raise ValueError(f"Missing workflow result: {next(iter(expected))}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description="Check the three rounds of the transfer workflow")
    parser.add_argument("report", type=Path)
    args = parser.parse_args()
    try:
        check(json.loads(args.report.read_bytes())["measurements"])
    except (OSError, KeyError, TypeError, ValueError) as error:
        raise SystemExit(f"Transfer workflow: {error}")
