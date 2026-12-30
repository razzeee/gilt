import json
from pathlib import Path
import sys
import unittest


def candidate_inputs(args):
    sys.path.append(str(Path(__file__).resolve().parent))
    from trial_comparison import candidate

    record = candidate(args.archive, args.revision, args.receipt, args.receipt_sha256)
    return {
        "revision": record["revision"],
        "archive_sha256": record["archive_sha256"],
        "manifest_sha256": record["manifest_sha256"],
        "receipt_sha256": args.receipt_sha256,
        "stages": {name: route["installation_sha256"] for name, route in record["stages"].items()},
    }


def run(log, run_tests, args):
    checks = [
        "test_trial_host.TrialHost.test_no_execution_cannot_qualify",
        "test_trial_host.TrialHost.test_source_for_another_manifest_is_rejected",
        "test_trial_host.TrialHost.test_stale_inputs_stop_before_execution",
    ]
    scope = "candidate identity and synthetic host fixtures"
    missing = ["independent host", "redistribution review", "release"]
    print(f"qualification: {scope}; candidate not executed")
    print("Requires a clean revision, archive, pinned receipt and c/direct builds")
    print("Missing evidence:", ", ".join(missing))
    for check in checks:
        print("Required:", check)

    def blocked(reason):
        print(f"qualification: {reason}", file=sys.stderr)
        return dict(run_tests(log, unittest.TestSuite()), tests="not run", scope=scope,
                    candidate_executed=False, missing_evidence=missing, preflight_error=reason)

    try:
        inputs = candidate_inputs(args)
    except OSError as error:
        path = Path(error.filename or "")
        root = args.receipt.absolute().parent
        for label, item in (("stage receipt", args.receipt), ("archive", args.archive),
                            ("manifest", Path(f"{args.archive}.json")),
                            ("signature", Path(f"{args.archive}.json.sig")),
                            ("allowed signers", root / "allowed-signers")):
            if path == item:
                return blocked(f"missing or unreadable {label}")
        for route in ("c", "direct"):
            if path.is_relative_to(root / route):
                return blocked(f"missing or unreadable {route} build")
        return blocked("missing or unreadable candidate input")
    except (KeyError, TypeError, json.JSONDecodeError, UnicodeError, RecursionError):
        return blocked("invalid candidate manifest or stage receipt")
    except ValueError as error:
        return blocked(str(error).partition(":")[0])
    tests = unittest.defaultTestLoader.loadTestsFromNames(checks)
    return dict(run_tests(log, tests), scope=scope, candidate_executed=False,
                missing_evidence=missing, candidate=inputs)
