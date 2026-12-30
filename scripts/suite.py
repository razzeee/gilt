import argparse
import hashlib
import json
import math
import os
from pathlib import Path
import re
import shutil
import stat
import subprocess
import sys
import tempfile
import time
import unittest


class Log:
    def __init__(self, path):
        self.errors = []
        self.file = path.open("x", encoding="utf-8", errors="backslashreplace")
        os.fchmod(self.file.fileno(), 0o600)
        self.file.write("\n")
        self.file.flush()
        os.fsync(self.file.fileno())
        self.file.seek(0)
        self.file.truncate()

    def failed(self, error):
        if not self.errors:
            message = f"tests.log: {error.strerror}"
            self.errors.append(message)
            print(message, file=sys.stderr)

    def write(self, text):
        if not self.errors:
            try:
                self.file.write(redact(text))
            except OSError as error:
                self.failed(error)

    def flush(self):
        if not self.errors:
            try:
                self.file.flush()
            except OSError as error:
                self.failed(error)

    def close(self):
        try:
            self.file.close()
        except OSError as error:
            self.failed(error)


def digest(path):
    if path and Path(path).is_file():
        with open(path, "rb") as source:
            return hashlib.file_digest(source, "sha256").hexdigest()


OPTIONAL = {
    ("test_self_host", "requires a previous installation"): "GILT_PREVIOUS_COMPILER",
    ("test_package_trial", "requires two C builds"): "GILT_TEST_PACKAGE",
    ("test_reproduce_trial", "requires a C build"): "GILT_TEST_REPRODUCE",
    ("test_support", "requires a production compiler"): "GILT_PRODUCTION",
    ("test_support", "requires publication checks"): "GILT_SUPPORT_BUILDS",
    ("test_trial_host", "needs the reviewed private trial"): "GILT_HOST_TRIAL",
    ("test_trial_review", "requires private archive pair"): "GILT_TRIAL_SOURCE",
    ("test_trial_source", "requires a private trial"): "GILT_TRIAL_ARCHIVE",
}
BENCHMARK = Path("evidence/assurance-routing-v1/progress.json")
PRIVATE = {value for key, value in os.environ.items() if value and
           (key.endswith(("TOKEN", "PASSWORD", "SECRET", "PRIVATE_KEY", "API_KEY"))
            or key in ("GILT_REFERENCE", "GILT_TRIAL_SOURCE", "GILT_HOST_TRIAL",
                       "GILT_TRIAL_ARCHIVE", "GILT_PREVIOUS_COMPILER", "GILT_PRODUCTION"))}


def redact(text):
    for value in PRIVATE:
        text = text.replace(value, "[redacted]")
    return text


def optional(name, reason):
    module = name.partition(".")[0]
    key = OPTIONAL.get((module, reason))
    if key:
        return not os.getenv(key)
    if module == "test_assurance_audit" and reason == "retained benchmark evidence required":
        return not BENCHMARK.exists()
    if module == "test_self_host" and reason == "build the reference with cargo build --locked --bin gilt":
        binary = Path(os.environ["CARGO_TARGET_DIR"]) / "debug/gilt"
        return "GILT_REFERENCE" not in os.environ and not binary.is_file()
    if module == "test_stage_source" and reason == "requires cached byteorder 1.5.0":
        home = Path(os.environ.get("CARGO_HOME", Path.home() / ".cargo"))
        return not any(home.glob("registry/cache/*/byteorder-1.5.0.crate"))
    return False


REQUIRED_TOOLS = ("gcc as ld sh bash mktemp mkdir rm cp cat sed cmp mv dirname z3 git gh "
                  "ssh-keygen node clang wasm-ld grep chmod sha256sum touch").split()


def fingerprint(value):
    return hashlib.sha256(json.dumps(value, sort_keys=True).encode()).hexdigest()


def directory_digest(directory, suffix=""):
    def unreadable(error):
        raise error

    files = {}
    for root, dirs, names in os.walk(directory, onerror=unreadable):
        if any((Path(root) / name).is_symlink() for name in dirs):
            return None
        for name in names:
            if name.endswith(suffix):
                path = Path(root) / name
                files[str(path)] = digest(path)
    return fingerprint(files) if files and all(files.values()) else None


def identity():
    def git(*args):
        return subprocess.check_output(["git", "--no-replace-objects", *args]).strip()

    changes = git("--no-optional-locks", "status", "--porcelain", "-z", "--untracked-files=all",
                  "--ignore-submodules=none")
    target = Path(os.environ["CARGO_TARGET_DIR"])
    reference = Path(os.getenv("GILT_REFERENCE", target / "debug/gilt"))
    home = Path(os.environ.get("CARGO_HOME", Path.home() / ".cargo"))
    inputs = {
        "reference": digest(reference),
        "benchmark": directory_digest(BENCHMARK.parent) if BENCHMARK.exists() else "absent",
        "selection": directory_digest("scripts", ".py"),
        "byteorder": fingerprint({str(p): digest(p) for p in home.glob("registry/cache/*/byteorder-1.5.0.crate")}),
        "runner": digest(__file__),
        "policy": digest("scripts/dev"),
    }
    unknown = []
    if any(entry and not entry.startswith(b"H ") for entry in git("ls-files", "-vz").split(b"\0")):
        unknown.append("Git index hides working files")
    if (reference.exists() or "GILT_REFERENCE" in os.environ) and (
            not inputs["reference"] or not os.access(reference, os.X_OK)
            or ("GILT_REFERENCE" not in os.environ and not reference.resolve().is_relative_to(target.resolve()))):
        unknown.append("reference")
    for key in ("GILT_PREVIOUS_COMPILER", "GILT_TRANSLATION_CHECKER", "GILT_TEST_CVC5", "GILT_Z3"):
        if os.getenv(key):
            inputs[key] = digest(shutil.which(os.environ[key]))
            if not inputs[key]:
                unknown.append(key)
    for key in set(OPTIONAL.values()) - {"GILT_PREVIOUS_COMPILER"} | {"GILT_TRIAL_REVISION"}:
        if os.getenv(key):
            unknown.append("revision-bound " + key)
    tools = {name: digest(shutil.which(name)) for name in
             [*REQUIRED_TOOLS, "rustc", "cargo", "cvc5"]}
    tools["python"] = digest(sys.executable)
    unknown.extend(name for name in [*REQUIRED_TOOLS, "python"] if not tools[name])
    unknown.extend(key for key in ("benchmark", "selection", "runner", "policy") if not inputs[key])
    environment = {key: value for key, value in os.environ.items()
                   if key.startswith(("GILT_", "CARGO_", "PYTHON", "LD_", "LC_", "RUST"))
                   or key in ("PATH", "HOME", "LANG", "TMPDIR", "CC", "CFLAGS", "SPLIT_ROOT")}
    return {
        "revision": git("rev-parse", "HEAD").decode(),
        "tree": git("rev-parse", "HEAD^{tree}").decode(),
        "changes": hashlib.sha256(changes).hexdigest() if changes else None,
        "tools": tools,
        "inputs": inputs,
        "environment": fingerprint([os.uname(), environment]),
        "unknown": sorted(unknown),
    }


def ids(suite):
    for test in suite:
        if isinstance(test, unittest.TestSuite):
            yield from ids(test)
        else:
            yield redact(test.id())


def run_tests(log, suite, allowed_skip=None):
    selection = list(ids(suite))
    result = unittest.TextTestRunner(stream=log, verbosity=2).run(suite)
    unexpected = [redact(test.id()) for test, reason in result.skipped
                  if not allowed_skip or not allowed_skip(test, reason)]
    return {
        "selection": selection,
        "tests": "passed" if result.wasSuccessful() else "failed",
        "coverage": "failed" if unexpected or not selection or result.testsRun != len(selection) else "passed",
        "unexpected_skips": unexpected,
        "counts": {"run": result.testsRun, "failures": len(result.failures),
                   "errors": len(result.errors), "skipped": len(result.skipped),
                   "expected_failures": len(result.expectedFailures),
                   "unexpected_successes": len(result.unexpectedSuccesses)},
        "unexpected_successes": [redact(test.id()) for test in result.unexpectedSuccesses],
        "failures": [redact(test.id()) for test, _ in result.failures],
        "errors": [redact(test.id()) for test, _ in result.errors],
        "skips": [{"id": redact(test.id()), "reason": redact(reason)}
                  for test, reason in result.skipped],
    }


def full(log):
    return run_tests(log, unittest.defaultTestLoader.discover("scripts", "test_*.py"),
                     lambda test, reason: optional(test.id(), reason))


def save(path, report):
    with tempfile.NamedTemporaryFile(mode="w", dir=path.parent, delete=False) as summary:
        try:
            json.dump(report, summary)
            summary.flush()
            os.fsync(summary.fileno())
            summary.close()
            Path(summary.name).replace(path)
        finally:
            Path(summary.name).unlink(missing_ok=True)


def standalone(log):
    from scripts.suite_standalone import run
    return run(log, run_tests)


def reference(log):
    from scripts.reference_suite import run
    return run(log, run_tests, BENCHMARK)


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


def qualification(log, args):
    checks = [
        "test_trial_host.TrialHost.test_no_execution_cannot_qualify",
        "test_trial_host.TrialHost.test_source_for_another_manifest_is_rejected",
        "test_trial_host.TrialHost.test_stale_inputs_stop_before_execution",
    ]
    scope = "local candidate identity and host fixtures"
    missing = ["independent host", "redistribution review", "release"]
    print(f"qualification: {scope}; requires a clean revision, archive, pinned receipt and c/direct builds")
    print("Missing evidence:", ", ".join(missing))
    for check in checks:
        print("Required:", check)

    def blocked(reason):
        print(f"qualification: {reason}", file=sys.stderr)
        return dict(run_tests(log, unittest.TestSuite()), tests="not run", scope=scope,
                    missing_evidence=missing, preflight_error=reason)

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
    result = run_tests(log, tests)
    for skip in result["skips"]:
        print(f"Skipped {skip['id']}: {skip['reason']}")
    return dict(result, scope=scope, missing_evidence=missing, candidate=inputs)


PROFILES = {"full": full, "standalone": standalone, "reference": reference, "qualification": qualification}


def receipt(directory):
    return directory.parent / f".{directory.name}.complete"


def local_record(path, output, reasons):
    directory = path.parent
    if path.name != "summary.json" or directory.parent.resolve() != output.resolve():
        raise ValueError
    log = directory / "tests.log"
    proof = receipt(directory)
    for item in (directory, path, log, proof):
        if item == proof and not proof.exists():
            reasons.append("no local completion record")
            continue
        info = item.lstat()
        kind = stat.S_ISDIR if item == directory else stat.S_ISREG
        if info.st_uid != os.getuid() or info.st_mode & 0o077 or not kind(info.st_mode):
            raise ValueError
    raw = path.read_bytes()
    if not reasons:
        saved = json.loads(proof.read_bytes())
        if saved["summary"] != hashlib.sha256(raw).hexdigest():
            reasons.append("summary changed")
        if saved["log"] != digest(log):
            reasons.append("log changed")
    return json.loads(raw)


def compare(args, output):
    reasons = []
    try:
        report = local_record(args.reuse, output, reasons)
        current = identity()
        selection = report["selection"]
        skips = report["skips"]
        expected = dict(version=1, profile=args.profile, tests="passed", coverage="passed",
                        capture="complete", capture_errors=[], unexpected_skips=[], failures=[],
                        unexpected_successes=[], errors=[], counts=dict(
                            run=len(selection), failures=0, errors=0, skipped=len(skips),
                            expected_failures=0, unexpected_successes=0))
        for key in ("tree", "environment"):
            if report[key] != current[key]:
                reasons.append(key)
        for key in ("tools", "inputs"):
            for name in sorted(current[key].keys() | report[key].keys()):
                if name not in report[key] or name not in current[key] or report[key][name] != current[key][name]:
                    reasons.append(f"{key}.{name}")
        for name in sorted(set(current["unknown"] + report["unknown"])):
            reasons.append(f"unknown identity: {name}")
        if report.get("stable") is not True:
            reasons.append("inputs changed during discovery")
        for key, value in expected.items():
            if json.dumps(report[key], sort_keys=True) != json.dumps(value, sort_keys=True):
                reasons.append(key)
        if not re.fullmatch("[0-9a-f]{40}|[0-9a-f]{64}", report["revision"] or ""):
            reasons.append("revision")
        duration = report["duration_seconds"]
        if type(duration) not in (int, float) or not math.isfinite(duration) or duration < 0:
            reasons.append("duration")
        if current["changes"] or report["changes"]:
            reasons.append("dirty working tree")
        if not isinstance(selection, list) or not selection or not all(isinstance(s, str) and s for s in selection):
            reasons.append("selection")
        if args.profile == "qualification":
            if current["revision"] != report["revision"] or args.revision != current["revision"]:
                reasons.append("qualification requires the exact candidate revision")
            elif not reasons:
                try:
                    if candidate_inputs(args) != report["candidate"]:
                        reasons.append("candidate changed")
                except (OSError, KeyError, TypeError, ValueError, RecursionError):
                    reasons.append("candidate inputs missing or changed")
        if any(args.profile != "full" or s["id"] not in selection
               or not optional(s["id"], s["reason"]) for s in skips):
            reasons.append("unexpected skips")
    except (OSError, ValueError, TypeError, KeyError, AttributeError, OverflowError, RecursionError,
            subprocess.CalledProcessError):
        reasons.append("invalid worktree record or unknown identity")
    if reasons:
        print("rerun required: " + ", ".join(reasons), file=sys.stderr)
        return 1
    print(f"reuse {args.profile}: clean tree and inputs match")
    if args.profile == "qualification":
        print("Missing evidence:", ", ".join(report["missing_evidence"]))
    return 0


def main():
    parser = argparse.ArgumentParser()
    profiles = parser.add_subparsers(dest="profile", required=True)
    for name in PROFILES:
        profile = profiles.add_parser(name)
        if name in ("full", "qualification"):
            profile.add_argument("--reuse", type=Path, metavar="SUMMARY")
        if name == "qualification":
            profile.add_argument("--archive", required=True, type=Path)
            profile.add_argument("--revision", required=True)
            profile.add_argument("--receipt", required=True, type=Path)
            profile.add_argument("--receipt-sha256", required=True)
    args = parser.parse_args()
    output = Path(os.environ["CARGO_TARGET_DIR"]) / "verification"
    if getattr(args, "reuse", None):
        return compare(args, output)
    try:
        output.mkdir(exist_ok=True)
        directory = Path(tempfile.mkdtemp(prefix=args.profile + "-", dir=output))
        log = Log(directory / "tests.log")
    except OSError as error:
        print(f"capture=incomplete: {output}: {error.strerror}", file=sys.stderr)
        return 3
    try:
        start = time.monotonic()
        before = identity()
        report = {"version": 1, "profile": args.profile, **before}
        run = PROFILES[args.profile]
        report.update(run(log, args) if args.profile == "qualification" else run(log))
        if args.profile in ("full", "qualification"):
            try:
                report["stable"] = before == identity()
            except (OSError, subprocess.CalledProcessError):
                report["stable"] = False
        report["duration_seconds"] = time.monotonic() - start
    except (OSError, subprocess.CalledProcessError) as error:
        print(f"capture=incomplete: {error}", file=sys.stderr)
        return 3
    finally:
        log.close()
    report["capture_errors"] = log.errors
    report["capture"] = "incomplete" if log.errors else "complete"
    try:
        summary = directory / "summary.json"
        save(summary, report)
        if (args.profile in ("full", "qualification") and report["tests"] == report["coverage"] == "passed"
                and not log.errors and not report["changes"]):
            save(receipt(directory), {"summary": digest(summary), "log": digest(directory / "tests.log")})
    except OSError as error:
        print(f"summary.json: {error.strerror}", file=sys.stderr)
        report["capture"] = "incomplete"
        display(directory, report)
        return 3
    display(directory, report)
    if report["tests"] != "passed" or report["coverage"] != "passed":
        return 1
    return 2 if log.errors else 0


def display(directory, report):
    counts = " ".join(f"{key}={value}" for key, value in report["counts"].items())
    print(f"{report['profile']}: tests={report['tests']} coverage={report['coverage']} "
          f"capture={report['capture']} {counts} {directory}")
    for key in ("failures", "errors", "unexpected_successes", "unexpected_skips"):
        for name in report[key]:
            print(f"{key}: {name}")


if __name__ == "__main__":
    try:
        raise SystemExit(main())
    except KeyboardInterrupt:
        print("interrupted: capture=incomplete", file=sys.stderr)
        raise SystemExit(130)
