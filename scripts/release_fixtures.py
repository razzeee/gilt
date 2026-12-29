import sys
import unittest


GROUPS = {
    "packaging": "test_package_trial",
    "matching source": "test_trial_source",
    "redistribution": "test_trial_review",
    "reproducibility": "test_reproduce_trial",
    "offline verification": "test_verify_release",
    "installation": "test_install_trial",
    "host qualification": "test_trial_host",
}

OPT_IN = {
    "test_package_trial.TrialPackage.test_relocated_trial": "two C builds",
    "test_reproduce_trial.Difference.test_build_records_both_archives_and_manifest": "C build",
    "test_trial_source.MatchingSource.test_incomplete_source_fails_before_bootstrap": "private trial",
    "test_trial_source.MatchingSource.test_conflicting_floor_fails_before_bootstrap": "private trial",
    "test_trial_source.MatchingSource.test_offline_rebuild": "private trial",
    "test_trial_review.Redistribution.test_verification_upload_requires_both_archives_and_matching_rebuild":
        "private archive pair",
    "test_trial_host.InstalledTrial.test_native_run_needs_the_actual_floor": "native host and private trial",
}


def fixtures(suite):
    for test in suite:
        if isinstance(test, unittest.TestSuite):
            yield from fixtures(test)
        elif test.id() not in OPT_IN:
            yield test


def main():
    for name, reason in OPT_IN.items():
        print(f"opt-in only: {name} ({reason})", file=sys.stderr)
    suite = unittest.TestSuite()
    for group, module in GROUPS.items():
        cases = list(fixtures(unittest.defaultTestLoader.loadTestsFromName(module)))
        if not cases:
            sys.exit(f"{group}: {module}: no required fixtures")
        print(f"{group}: {module} ({len(cases)} fixtures)", file=sys.stderr)
        suite.addTests(cases)
    if not suite.countTestCases():
        sys.exit("No release fixtures selected")
    result = unittest.TextTestRunner(verbosity=2).run(suite)
    if result.skipped:
        sys.exit(f"Release fixtures failed: {len(result.skipped)} required tests skipped")
    return int(not result.wasSuccessful())


if __name__ == "__main__":
    sys.exit(main())
