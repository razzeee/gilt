import os
from pathlib import Path
import subprocess
import sys
import unittest

from scripts import release_fixtures


REQUIRED = {
    "packaging": "test_package_trial",
    "matching source": "test_trial_source",
    "redistribution": "test_trial_review",
    "reproducibility": "test_reproduce_trial",
    "offline verification": "test_verify_release",
    "installation": "test_install_trial",
    "host qualification": "test_trial_host",
}


def command(log, name, *args):
    def check():
        result = subprocess.run([sys.executable, *args], stdout=subprocess.PIPE,
                                stderr=subprocess.STDOUT, text=True, errors="replace")
        log.write(result.stdout)
        if result.returncode:
            raise AssertionError(f"{name} exited with {result.returncode}")

    check.__name__ = name
    return unittest.FunctionTestCase(check)


def run(log, run_tests):
    print("standalone: doctor test, smoke, scanner generation, bootstrap, workflow checks, release fixtures")
    print("requires: Linux x86_64, Python 3, Bash, GCC, Z3, Node.js, Clang, wasm-ld, Git, gh, "
          "ssh-keygen, grep, chmod, sha256sum, touch and the shell tools in doctor test")
    excluded = {"reference": "Rust compiler comparisons", "qualification": "candidate checks",
                "benchmark": "retained evidence", **release_fixtures.OPT_IN}
    for name, reason in excluded.items():
        print(f"excluded: {name} ({reason})")
    sys.path.insert(0, str(Path("scripts").resolve()))
    os.environ["GILT_REQUIRE_WASM"] = "1"
    suite = unittest.TestSuite([
        command(log, "doctor test", "scripts/doctor.py", "test"),
        command(log, "smoke", "scripts/smoke.py"),
        command(log, "bootstrap/generate.py", "bootstrap/generate.py", "--from-c-seed", "--check"),
    ])
    missing = []
    bootstrap = subprocess.run(["sh", "scripts/check-bootstrap.sh", "--list"],
                               stdout=subprocess.PIPE, text=True)
    names = bootstrap.stdout.split() if not bootstrap.returncode else []
    if not names:
        missing.append("bootstrap")
    for name in [*names, "scripts.test_reference_workflow", "scripts.test_release_policy",
                 "scripts.test_release_fixtures"]:
        loader = unittest.TestLoader()
        tests = loader.loadTestsFromName(name)
        if loader.errors or not tests.countTestCases():
            missing.append(name)
        suite.addTests(tests)
    groups = {}
    for group, module in REQUIRED.items():
        if release_fixtures.GROUPS.get(group) != module:
            missing.append(group)
    for group, module in release_fixtures.GROUPS.items():
        loader = unittest.TestLoader()
        cases = list(release_fixtures.fixtures(loader.loadTestsFromName(module)))
        if (loader.errors or not cases) and group not in missing:
            missing.append(group)
        groups[group] = len(cases)
        print(f"{group}: {module} ({len(cases)} fixtures)", flush=True)
        suite.addTests(cases)
    for name in missing:
        print(f"missing required group: {name}")
    report = run_tests(log, suite)
    for skip in report["skips"]:
        print(f"skipped: {skip['id']}: {skip['reason']}")
    if missing:
        report["coverage"] = "failed"
    return {**report, "excluded": excluded, "missing_groups": missing, "fixture_groups": groups}
