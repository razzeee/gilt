import unittest
from dataclasses import replace

from release_policy import Candidate, Policy, Review, Result, Tag, Workflow


class ReleasePolicy(unittest.TestCase):
    def setUp(self):
        self.build = Workflow("test-owner", "test-owner/gilt", ".github/workflows/test.yml")
        self.policy = Policy(frozenset({"reviewer"}), frozenset({"maintainer"}), self.build)
        self.candidate = Candidate("2026.12.0-alpha.1", "a" * 40, "x86_64-unknown-linux-gnu",
                                   "1" * 64, "2" * 64, "3" * 64, "4" * 64)
        self.review = Review("reviewer", "approved", "4" * 64)
        self.checks = {name: Result(name, self.candidate, self.build, "passed")
                       for name in ("inventory", "matching_source", "privacy")}

    def test_even_temporary_transfers_require_privacy_for_this_build(self):
        privacy = self.checks.pop("privacy")
        for result in (None, replace(privacy, status="skipped"),
                       replace(privacy, workflow=replace(self.build, publisher="other")),
                       replace(privacy, candidate=replace(self.candidate, source_sha256="5" * 64))):
            with self.assertRaisesRegex(ValueError, "privacy"):
                self.policy.require_distribution(self.candidate, self.review,
                                                 self.checks | {"privacy": result})

    def test_review_allows_verification_transfer_only(self):
        self.policy.require_distribution(self.candidate, self.review, self.checks)
        with self.assertRaisesRegex(ValueError, "self_hosted"):
            self.policy.require_publication(self.candidate, self.review, self.checks, None)
        with self.assertRaisesRegex(ValueError, "review"):
            self.policy.require_distribution(self.candidate, None, self.checks)

    def test_inventory_result_cannot_stand_in_for_matching_source(self):
        self.checks["matching_source"] = self.checks["inventory"]
        with self.assertRaisesRegex(ValueError, "matching_source"):
            self.policy.require_distribution(self.candidate, self.review, self.checks)

    def test_candidate_metadata_cannot_supply_review(self):
        claimed = dict(vars(self.review), authenticated=True)
        with self.assertRaisesRegex(ValueError, "review"):
            self.policy.require_distribution(self.candidate, claimed, self.checks)

    def test_missing_bindings_cannot_match_each_other(self):
        for field in ("revision", "archive_sha256", "source_sha256", "manifest_sha256",
                      "inventory_sha256", "version", "target"):
            with self.subTest(field=field), self.assertRaises(ValueError):
                replace(self.candidate, **{field: ""})
        with self.assertRaises(ValueError):
            replace(self.build, publisher="")
        with self.assertRaises(ValueError):
            replace(self.policy, reviewers="reviewer")
        with self.assertRaises(ValueError):
            replace(self.policy, tag_creators=frozenset({""}))

    def qualified(self):
        names = ("self_hosted", "rust_reference", "compatibility",
                 "clean_rebuild", "independent_rebuild", "native_host", "upgrade")
        return self.checks | {name: Result(name, self.candidate, self.build, "passed")
                              for name in names}

    def promotion(self, candidate):
        return {name: Result(name, candidate, self.build, "passed", promotion_run="current")
                for name in ("self_hosted", "rust_reference", "compatibility", "native_host")}

    def require_promotion(self, candidate, checks):
        self.policy.require_promotion_checks(candidate, checks, host="x86_64-unknown-linux-gnu",
                                             run="current")

    def test_timing_cannot_block_or_replace_correctness(self):
        for version in (self.candidate.version, "2026.12.0"):
            candidate = replace(self.candidate, version=version)
            tag = Tag(self.build.repository, "v" + version, candidate.revision, "maintainer", True, True)
            for status in (None, "inconclusive", "over-budget", "passed"):
                with self.subTest(version=version, timing=status):
                    checks = {name: replace(result, candidate=candidate)
                              for name, result in self.qualified().items()}
                    checks["provenance"] = Result("provenance", candidate, self.build, "passed")
                    if status:
                        checks["performance"] = Result("performance", candidate, self.build, status)
                    self.policy.require_publication(candidate, self.review, checks, tag)
                    promotion = self.promotion(candidate)
                    if status:
                        promotion["performance"] = checks["performance"]
                    self.require_promotion(candidate, promotion)
                    del checks["rust_reference"]
                    del promotion["rust_reference"]
                    with self.assertRaisesRegex(ValueError, "rust_reference"):
                        self.policy.require_publication(candidate, self.review, checks, tag)
                    with self.assertRaisesRegex(ValueError, "rust_reference"):
                        self.require_promotion(candidate, promotion)

    def test_reference_required_for_promotion_even_after_alpha_qualification(self):
        require = self.require_promotion
        checks = self.promotion(self.candidate)
        require(self.candidate, checks)
        for result in (None, replace(checks["rust_reference"], status="skipped"),
                       replace(checks["rust_reference"], candidate=replace(self.candidate, revision="b"*40))):
            with self.assertRaisesRegex(ValueError, "rust_reference"):
                require(self.candidate, checks | {"rust_reference": result})
        exception = replace(checks["compatibility"], differences=("unsupported exhaustive domain",))
        checks["compatibility"] = exception
        trial = self.qualified()
        trial["compatibility"] = replace(exception, promotion_run=None)
        with self.assertRaisesRegex(ValueError, "compatibility"):
            self.policy.require_qualification(self.candidate, self.review, trial)
        with self.assertRaisesRegex(ValueError, "compatibility"):
            require(self.candidate, checks)

    def test_successful_trial_cannot_supply_promotion_evidence(self):
        trial = self.qualified()
        self.policy.require_qualification(self.candidate, self.review, trial)
        fresh = self.promotion(self.candidate)
        for name, result in fresh.items():
            for stale in (trial[name], replace(result, promotion_run="previous")):
                with self.subTest(name=name, run=stale.promotion_run), self.assertRaisesRegex(
                        ValueError, f"{name}: .*promotion run"):
                    self.require_promotion(self.candidate, fresh | {name: stale})

    def test_promotion_requires_the_requested_host_and_a_fresh_run_id(self):
        checks = self.promotion(self.candidate)
        with self.assertRaisesRegex(ValueError, "host"):
            self.policy.require_promotion_checks(self.candidate, checks, host="aarch64-apple-darwin",
                                                 run="current")
        for run in (None, "", " "):
            with self.subTest(run=run), self.assertRaises(ValueError):
                self.policy.require_promotion_checks(self.candidate, self.qualified(),
                                                     host=self.candidate.target, run=run)

    def test_successful_trial_cannot_excuse_a_regression(self):
        trial = self.qualified()
        self.policy.require_qualification(self.candidate, self.review, trial)
        checks = self.promotion(self.candidate)
        for name, result in checks.items():
            for bad in (replace(result, status="failed"), replace(result, status="skipped"),
                        replace(result, candidate=replace(self.candidate, archive_sha256="9" * 64)),
                        replace(result, workflow=replace(self.build, publisher="other"))):
                with self.subTest(name=name, result=bad), self.assertRaisesRegex(ValueError, name):
                    self.require_promotion(self.candidate, checks | {name: bad})
        for difference in ("new regression", "incorrect verification", "silent fallback"):
            bad = replace(checks["compatibility"], differences=(difference,))
            with self.subTest(difference=difference), self.assertRaisesRegex(ValueError, "compatibility"):
                self.require_promotion(self.candidate, checks | {"compatibility": bad})

    def test_unapproved_differences_fail_even_on_alpha(self):
        for version, difference in (("2026.12.18446744073709551616-alpha.1", "unsupported exhaustive domain"),
                                    ("2026.12.0-alpha.1٢", "unsupported exhaustive domain"),
                                    ("2026.12.0", "unsupported exhaustive domain"),
                                    ("2026.12.0-beta.1", "unsupported exhaustive domain"),
                                    ("2026.12.0-alpha.1", "test FILE --json (repaired identity)"),
                                    ("2026.12.0-alpha.1", "new refusal")):
            candidate = replace(self.candidate, version=version)
            checks = {name: replace(result, candidate=candidate)
                      for name, result in self.qualified().items()}
            checks["compatibility"] = replace(checks["compatibility"], differences=(difference,))
            with self.subTest(version=version, difference=difference), self.assertRaisesRegex(
                    ValueError, "compatibility"):
                self.policy.require_qualification(candidate, self.review, checks)

    def test_require_every_check_for_the_same_bytes(self):
        require = self.policy.require_qualification
        checks = self.qualified()
        require(self.candidate, self.review, checks)
        for name, result in checks.items():
            missing = checks.copy()
            del missing[name]
            for bad in (missing, checks | {name: replace(result, status="skipped")},
                        checks | {name: replace(result, status="failed")}):
                with self.subTest(name=name), self.assertRaisesRegex(ValueError, name):
                    require(self.candidate, self.review, bad)
        for field, value in (("archive_sha256", "5" * 64), ("source_sha256", "6" * 64),
                             ("manifest_sha256", "7" * 64), ("revision", "b" * 40),
                             ("target", "other"), ("version", "2026.12.0-alpha.2")):
            stale = replace(self.candidate, **{field: value})
            bad = replace(checks["rust_reference"], candidate=stale)
            with self.subTest(field=field), self.assertRaisesRegex(ValueError, "rust_reference"):
                require(self.candidate, self.review, checks | {"rust_reference": bad})

    def test_each_performance_claim_needs_matching_measurements(self):
        tag = Tag(self.build.repository, "v2026.12.0-alpha.1", "a" * 40, "maintainer", True, True)
        claims = ("Cold builds took 4 s", "Repeated edits took 25 ms")
        checks = self.qualified() | {
            name: Result(name, self.candidate, self.build, "passed")
            for name in ("performance", "provenance", "performance_claim:" + claims[0])
        }
        name = "performance_claim:" + claims[1]
        measured = Result(name, self.candidate, self.build, "passed")
        for require in (self.policy.require_signing, self.policy.require_publication):
            for bad in (None, checks["performance"], replace(measured, status="inconclusive"),
                        replace(measured, candidate=replace(self.candidate, revision="b" * 40))):
                with self.assertRaisesRegex(ValueError, "Repeated edits"):
                    require(self.candidate, self.review, checks | {name: bad}, tag,
                            performance_claims=claims)
            require(self.candidate, self.review, checks | {name: measured}, tag,
                    performance_claims=claims)

    def test_tag_and_provenance_cannot_replace_review(self):
        require = self.policy.require_publication
        tag = Tag("test-owner/gilt", "v2026.12.0-alpha.1", "a" * 40, "maintainer", True, True)
        provenance = Result("provenance", self.candidate, self.build, "passed")
        checks = self.qualified() | {"provenance": provenance}
        require(self.candidate, self.review, checks, tag)
        for review in (None, replace(self.review, reviewer="maintainer"),
                       replace(self.review, decision="pending"),
                       replace(self.review, inventory_sha256="9" * 64)):
            with self.assertRaisesRegex(ValueError, "review"):
                require(self.candidate, review, checks, tag)
        for bad in (None, replace(tag, creator="reviewer"), replace(tag, protected=False),
                    replace(tag, on_main=False), replace(tag, repository="other/gilt"),
                    replace(tag, name="v2026.12.0"), replace(tag, revision="b" * 40)):
            with self.assertRaisesRegex(ValueError, "tag"):
                require(self.candidate, self.review, checks, bad)
        with self.assertRaisesRegex(ValueError, "provenance"):
            require(self.candidate, self.review, self.qualified(), tag)
        for workflow in (replace(self.build, publisher="other"),
                         replace(self.build, repository="other/gilt"),
                         replace(self.build, path=".github/workflows/other.yml")):
            with self.assertRaisesRegex(ValueError, "provenance"):
                require(self.candidate, self.review,
                        checks | {"provenance": replace(provenance, workflow=workflow)}, tag)
