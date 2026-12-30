import argparse
from contextlib import contextmanager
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

from scripts.full_suite import (BENCHMARK, OPTIONAL, REVISION_INDEPENDENT, byteorder,
                                missing_groups, optional, reference_path)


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


PRIVATE = {value for key, value in os.environ.items() if value and
           (key.endswith(("TOKEN", "PASSWORD", "SECRET", "PRIVATE_KEY", "API_KEY"))
            or key in ("APPLICATION_ENGINE", "GILT_REFERENCE", "GILT_TRIAL_SOURCE", "GILT_HOST_TRIAL",
                       "GILT_TRIAL_ARCHIVE", "GILT_PREVIOUS_COMPILER", "GILT_PRODUCTION"))}


def redact(text):
    for value in PRIVATE:
        text = text.replace(value, "[redacted]")
    return text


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


def identity(profile):
    def git(*args):
        return subprocess.check_output(["git", "--no-replace-objects", *args]).strip()

    changes = git("--no-optional-locks", "status", "--porcelain", "-z", "--untracked-files=all",
                  "--ignore-submodules=none")
    inputs = {
        "selection": directory_digest("scripts", ".py"),
        "runner": digest(__file__),
        "policy": digest("scripts/dev"),
    }
    unknown = []
    if any(entry and not entry.startswith(b"H ") for entry in git("ls-files", "-vz").split(b"\0")):
        unknown.append("Git index hides working files")
    required = ["git", "bash", "dirname"] if profile == "qualification" else REQUIRED_TOOLS
    tools = {name: digest(shutil.which(name)) for name in required}
    tools["python"] = digest(sys.executable)
    prefixes = ("PYTHON", "LD_", "LC_", "GIT_")
    keys = {"PATH", "HOME", "LANG", "TMPDIR"}
    commands = set()
    paths = set()
    if profile != "qualification":
        keys.update(("CC", "CFLAGS", "GILT_Z3", "GILT_TEST_CVC5", "GILT_REQUIRE_WASM"))
        commands.update(("CC", "GILT_Z3", "GILT_TEST_CVC5"))
    if profile in ("reference", "full"):
        paths.add("GILT_PREVIOUS_COMPILER")
        reference = reference_path()
        target = Path(os.environ["CARGO_TARGET_DIR"])
        if "GILT_REFERENCE" in os.environ or reference.exists() or reference.is_symlink():
            inputs["reference"] = digest(reference)
            if not inputs["reference"] or not os.access(reference, os.X_OK) or (
                    "GILT_REFERENCE" not in os.environ and not reference.resolve().is_relative_to(target.resolve())):
                unknown.append("reference")
        else:
            inputs["reference"] = None
        inputs["benchmark"] = directory_digest(BENCHMARK.parent) if BENCHMARK.exists() else "absent"
        keys.update(("GILT_REFERENCE", "GILT_PREVIOUS_COMPILER"))
    if profile == "full":
        prefixes += ("GILT_", "CARGO_", "RUST")
        keys.update(("APPLICATION_ENGINE", "SPLIT_ROOT", "PROOF_Z3"))
        paths.update(("APPLICATION_ENGINE", "GILT_TRANSLATION_CHECKER"))
        commands.add("PROOF_Z3")
        crates = {str(p): digest(p) for p in byteorder()}
        inputs["byteorder"] = fingerprint(crates) if all(crates.values()) else None
        for key in {key for _, key in OPTIONAL.values()} - paths | {"GILT_TRIAL_REVISION", "GILT_HOST_SOURCE"}:
            if os.getenv(key):
                unknown.append("revision-bound " + key)
        for name in ("rustc", "cargo", "flock"):
            tools[name] = digest(shutil.which(name))
        tools["time"] = digest("/usr/bin/time")
        tools["cvc5"] = digest(shutil.which("cvc5")) or "absent"
    for key in (commands | paths) & os.environ.keys():
        value = os.environ[key]
        executable = Path(value).absolute() if key in paths else shutil.which(value)
        inputs[key] = digest(executable) if executable and os.access(executable, os.X_OK) else None
    unknown.extend(name for name, value in tools.items() if not value)
    unknown.extend(key for key, value in inputs.items() if not value and key != "reference")
    environment = {key: value for key, value in os.environ.items()
                   if key.startswith(prefixes) or key in keys}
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


def full(log, args):
    print("full: discover scripts/test_*.py; require all reviewed test groups")
    print("Requires Linux x86_64, Python 3.11 or later, Rust, Cargo, GNU time, flock and",
          ", ".join(REQUIRED_TOOLS), flush=True)
    result = run_tests(log, unittest.defaultTestLoader.discover("scripts", "test_*.py"),
                       lambda test, reason: optional(test.id(), reason))
    missing = missing_groups(result["selection"])
    for group in missing:
        print(f"missing required group: {group}")
    if missing:
        result["coverage"] = "failed"
    return dict(result, missing_groups=missing,
                revision_independent=bool(result["selection"]) and set(result["selection"]) <= REVISION_INDEPENDENT)


@contextmanager
def staged(path, report):
    with tempfile.NamedTemporaryFile(mode="w", dir=path.parent, delete=False) as summary:
        try:
            json.dump(report, summary)
            summary.flush()
            os.fsync(summary.fileno())
            summary.close()
            yield Path(summary.name)
            Path(summary.name).replace(path)
        finally:
            Path(summary.name).unlink(missing_ok=True)


def standalone(log, args):
    from scripts.suite_standalone import run
    return run(log, run_tests)


def reference(log, args):
    from scripts.reference_suite import run
    return run(log, run_tests, BENCHMARK)


def qualification(log, args):
    from scripts.suite_qualification import run
    return run(log, run_tests, args)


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


def comparison(args, output):
    reasons = []
    report = {}
    try:
        report = local_record(args.reuse, output, reasons)
        current = identity(args.profile)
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
        if args.profile == "full":
            if missing_groups(selection):
                reasons.append("missing required groups")
            if current["revision"] != report["revision"] and (
                    report.get("revision_independent") is not True or not set(selection) <= REVISION_INDEPENDENT):
                reasons.append("selection requires the exact revision")
        if args.profile == "qualification":
            from scripts.suite_qualification import candidate_inputs
            if current["revision"] != report["revision"] or args.revision != current["revision"]:
                reasons.append("qualification requires the exact candidate revision")
            else:
                try:
                    if candidate_inputs(args) != report["candidate"]:
                        reasons.append("candidate changed")
                except (OSError, KeyError, TypeError, ValueError, RecursionError):
                    reasons.append("candidate inputs missing or changed")
        if any(args.profile != "full" or s["id"].partition(" (")[0] not in selection
               or not optional(s["id"], s["reason"]) for s in skips):
            reasons.append("unexpected skips")
    except (OSError, ValueError, TypeError, KeyError, AttributeError, OverflowError, RecursionError,
            subprocess.CalledProcessError):
        reasons.append("invalid worktree record or unknown identity")
    return report, reasons


def compare(args, output):
    report, reasons = comparison(args, output)
    if reasons:
        print("rerun required: " + ", ".join(reasons), file=sys.stderr)
        return 1
    print(f"reuse {args.profile}: clean tree and inputs match")
    if args.profile == "qualification":
        print(f"{report['scope']}; candidate not executed")
        print("Missing evidence:", ", ".join(report["missing_evidence"]))
    return 0


def main():
    parser = argparse.ArgumentParser()
    if sys.version_info < (3, 11):
        parser.error("suite requires Python 3.11 or later")
    profiles = parser.add_subparsers(dest="profile", required=True)
    for name in (*PROFILES, "retirement"):
        profile = profiles.add_parser(name)
        if name == "retirement":
            profile.add_argument("--full-summary", type=Path)
        if name in ("full", "qualification"):
            profile.add_argument("--reuse", type=Path, metavar="SUMMARY")
        if name in ("qualification", "retirement"):
            required = name == "qualification"
            profile.add_argument("--archive", required=required, type=Path)
            profile.add_argument("--revision", required=required)
            profile.add_argument("--receipt", required=required, type=Path)
            profile.add_argument("--receipt-sha256", required=required)
    args = parser.parse_args()
    output = Path(os.environ["CARGO_TARGET_DIR"]) / "verification"
    if args.profile == "retirement":
        from scripts.suite_retirement import readiness
        report = readiness(args, output, comparison)
        print(json.dumps(report, indent=2))
        return 0 if report["ready"] else 1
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
        before = identity(args.profile)
        report = {"version": 1, "profile": args.profile, **before}
        run = PROFILES[args.profile]
        report.update(run(log, args))
        if args.profile in ("full", "qualification"):
            try:
                report["stable"] = before == identity(args.profile)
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
    summary = directory / "summary.json"
    destination = summary
    try:
        with staged(summary, report) as pending:
            if (args.profile in ("full", "qualification") and report["tests"] == report["coverage"] == "passed"
                    and not log.errors and not report["changes"]):
                destination = receipt(directory)
                proof = {"summary": digest(pending), "log": digest(directory / "tests.log")}
                with staged(destination, proof):
                    pass
                destination = summary
    except OSError as error:
        message = f"{destination.name}: {error.strerror}"
        print(message, file=sys.stderr)
        report["capture_errors"].append(message)
        report["capture"] = "incomplete"
        if destination != summary:
            try:
                with staged(summary, report):
                    pass
            except OSError as retry:
                print(f"summary.json: {retry.strerror}", file=sys.stderr)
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
    for skip in report["skips"]:
        print(f"skipped: {skip['id']}: {skip['reason']}")
    for key in ("failures", "errors", "unexpected_successes", "unexpected_skips"):
        for name in report[key]:
            print(f"{key}: {name}")


if __name__ == "__main__":
    try:
        raise SystemExit(main())
    except KeyboardInterrupt:
        print("interrupted: capture=incomplete", file=sys.stderr)
        raise SystemExit(130)
