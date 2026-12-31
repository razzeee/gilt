import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import check_trial_capabilities as trial


class TrialCapabilities(unittest.TestCase):
    def setUp(self):
        self.inventory = json.loads(trial.INVENTORY.read_text())

    def test_reviewed_inventory(self):
        trial.check(self.inventory)
        trial.check_guide(self.inventory, trial.GUIDE.read_text())

    def test_guidance_rejects_drift(self):
        response = trial.RESPONSE.read_text()
        for before, after in ((trial.read_version(trial.ROOT), "2001.1.0"),
                              ("Try a file offline", "Old instructions")):
            with self.subTest(before=before), self.assertRaises(ValueError):
                trial.check_guidance(self.inventory, response.replace(before, after))

    def test_regeneration_rejects_an_unavailable_skill_command(self):
        with tempfile.TemporaryDirectory() as work:
            skill = Path(work) / "SKILL.md"
            skill.write_text(trial.SKILL.read_text().replace("gilt samples keep.gilt", "gilt lint keep.gilt"))
            with patch.object(trial, "SKILL", skill):
                response = trial.render_guidance(trial.RESPONSE.read_text())
                with self.assertRaisesRegex(ValueError, "unavailable standalone skill command: lint"):
                    trial.check_guidance(self.inventory, response)

    def test_regeneration_cannot_change_trial_constraints(self):
        for section, key, wrong in (
            ("exhaustive", "types", [*self.inventory["exhaustive"]["types"], "u64"]),
            ("exhaustive", "types", [t for t in self.inventory["exhaustive"]["types"] if t != "Result<bool,bool>"]),
            ("exhaustive", "inputs_before_preconditions", 65537),
            ("timeout_ms", "minimum", -1),
            ("timeout_ms", "maximum", 60001),
            ("timeout_ms", "default", 0),
            ("diagnostics", "proof-incomplete", "The proof succeeded."),
            ("budgets", "GILT_TOKEN_BYTES", "Unlimited."),
            ("build_options", "--optimize", ["yes"]),
        ):
            with self.subTest(section=section, key=key):
                data = json.loads(trial.INVENTORY.read_text())
                data[section][key] = wrong
                trial.check_guide(data, trial.render_guide(data))
                with self.assertRaisesRegex(ValueError, key):
                    trial.check(data)

    def test_regenerated_skill_refuses_unavailable_request_variants(self):
        with tempfile.TemporaryDirectory() as work:
            skill = Path(work) / "SKILL.md"
            original = trial.SKILL.read_text()
            for request in ("gilt build --emit static", "gilt samples --json", "gilt samples keep.gilt --json",
                            "gilt baseline FILE --pin-dependencies",
                            "gilt baseline FILE --pin-dependencies --out TRUSTED.json --modular",
                            "gilt baseline FILE --pin-dependencies --out TRUSTED.json --json"):
                with self.subTest(request=request), patch.object(trial, "SKILL", skill):
                    skill.write_text(original + f"\nRun `{request}`.\n")
                    response = trial.render_guidance(trial.RESPONSE.read_text())
                    with self.assertRaises(ValueError) as error:
                        trial.check_guidance(self.inventory, response)
                    self.assertEqual(str(error.exception),
                                     "unavailable standalone skill command: " + request.removeprefix("gilt "))

    def test_pinned_baseline_is_an_optional_inline_request(self):
        baseline = self.inventory["operations"]["baseline SOURCE --out FILE"]
        self.assertIn("--pin-dependencies", baseline["limits"])
        self.assertEqual(baseline["proof"], "inline")
        self.assertEqual(baseline["formats"], ["human"])
        self.inventory["unsupported"]["unsupported-proof"].append("baseline --pin-dependencies")
        with self.assertRaisesRegex(ValueError, "baseline --pin-dependencies"):
            trial.check(self.inventory)

    def test_host_requirements_cannot_be_removed(self):
        self.inventory["host"] = "Any operating system."
        with self.assertRaisesRegex(ValueError, "host"):
            trial.check(self.inventory)

    def test_build_checks_cannot_swap_timeout_flags(self):
        replay = self.inventory["build_checks"]["--require-replay FILE"]
        translation = self.inventory["build_checks"]["--require-translation-validation"]
        replay["timeout"], translation["timeout"] = translation["timeout"], replay["timeout"]
        with self.assertRaisesRegex(ValueError, "timeout"):
            trial.check(self.inventory)

    def test_translation_refusal_requires_zero_checked_inputs_and_bounded_objects(self):
        check = self.inventory["build_checks"]["--require-translation-validation"]
        limits = check["limits"]
        for required, wrong in (
            ("exit 1", "exit 2"),
            ("one UTF-8 JSON object", "a JSON value"),
            ("unique keys", "duplicate keys"),
            ("at most 128 fields per object", "at most 129 fields per object"),
            ('top-level `translation_validation` to `"unsupported"`', 'any `translation_validation` to `"failed"`'),
            ("Omit `inputs_checked` or set it to integer zero", "Allow nonzero `inputs_checked`"),
        ):
            with self.subTest(required=required):
                self.assertIn(required, limits)
                check["limits"] = limits.replace(required, wrong)
                trial.check_guide(self.inventory, trial.render_guide(self.inventory))
                with self.assertRaisesRegex(ValueError, "limits"):
                    trial.check(self.inventory)

    def test_regenerated_guide_cannot_strengthen_existing_scopes(self):
        for section, request, claim in (
            ("operations", "verify [PATH]", "modular proof"),
            ("operations", "preview FILE --function NAME --baseline FILE --expect SHA256 --body EXPR",
             "symbolic proof"),
            ("build_checks", "--require-replay FILE", "executable verification"),
        ):
            with self.subTest(request=request):
                data = json.loads(trial.INVENTORY.read_text())
                data[section][request]["proof"] = claim
                intro = trial.GUIDE.read_text().partition(trial.HEADING)[0]
                trial.check_guide(data, intro + "\n".join(trial.tables(data)) + "\n")
                with self.assertRaisesRegex(ValueError, "scope"):
                    trial.check(data)

    def test_project_verification_cannot_substitute_for_file_coverage(self):
        del self.inventory["operations"]["check FILE"]
        with self.assertRaisesRegex(ValueError, "check FILE"):
            trial.check(self.inventory)

    def test_regeneration_cannot_hide_a_stronger_claim_in_limits(self):
        for section, request, claim in (
            ("operations", "verify [PATH]", "Includes modular verification."),
            ("operations", "runtime SOURCE --verify", "Use --json for proof failures."),
            ("operations", "runtime SOURCE --out OUTPUT", "Prints the proof to stdout."),
            ("routes", "wasm module c", "Proves the generated module correct."),
            ("build_checks", "--require-replay FILE", "Verifies the executable."),
        ):
            with self.subTest(request=request):
                data = json.loads(trial.INVENTORY.read_text())
                data[section][request]["limits"] += " " + claim
                with self.assertRaisesRegex(ValueError, "limits"):
                    trial.check(data)

    def test_reference_wasm_backend_is_not_an_installed_route(self):
        self.inventory["routes"]["wasm module wasm"] = self.inventory["routes"]["wasm module c"]
        with self.assertRaisesRegex(ValueError, "wasm module wasm"):
            trial.check(self.inventory)

    def test_versioned_check_needs_its_own_scope(self):
        del self.inventory["operations"]["--cli-version 2 check [PATH]"]
        with self.assertRaisesRegex(ValueError, "--cli-version 2 check"):
            trial.check(self.inventory)

    def test_guide_cannot_advertise_an_unavailable_route(self):
        stale = trial.GUIDE.read_text() + "\n`native staticlib llvm` is available.\n"
        with self.assertRaisesRegex(ValueError, "stale"):
            trial.check_guide(self.inventory, stale)

    def test_stronger_proof_cannot_be_advertised_as_an_ordinary_request(self):
        operations = self.inventory["operations"]
        operations["verify [PATH] --modular"] = dict(operations["verify [PATH]"], formats=["human"])
        with self.assertRaisesRegex(ValueError, "modular"):
            trial.check(self.inventory)

    def test_runtime_output_depends_on_destination_and_success(self):
        operations = self.inventory["operations"]
        verify = operations["runtime SOURCE --verify"]
        build = operations["runtime SOURCE --out OUTPUT"]
        self.assertCountEqual(verify["formats"], ["human", "json"])
        self.assertEqual(build["formats"], ["human"])
        self.assertIn("JSON to stdout", verify["limits"])
        self.assertIn("silent", build["limits"])
        self.assertIn("program and build.json", build["limits"])
        self.assertIn("source_proof", build["limits"])
        for row in (verify, build):
            self.assertIn("human diagnostics to stderr and exit 2", row["limits"])
        self.assertIn("runtime --json", self.inventory["unsupported"]["unsupported-option"])
        self.assertEqual(self.inventory["outcomes"]["runtime --json"],
                         {"status": "invalid", "exit": 2, "code": "unsupported-option"})
        verify["formats"].remove("human")
        trial.check_guide(self.inventory, trial.render_guide(self.inventory))
        with self.assertRaisesRegex(ValueError, "formats"):
            trial.check(self.inventory)

    def test_runtime_and_project_proof_diagnostics(self):
        for request, status, code in (
            ("runtime solver timeout or unknown", "incomplete", "proof-incomplete"),
            ("runtime malformed solver response", "incomplete", "proof-incomplete"),
            ("runtime model extraction failure", "incomplete", "proof-incomplete"),
            ("runtime missing or unexecutable Z3", "incomplete", "missing-dependency"),
            ("runtime missing or unexecutable C compiler", "incomplete", "missing-dependency"),
            ("unsupported runtime verification", "invalid", "unsupported-proof"),
            ("runtime verification without obligations", "invalid", "unsupported-proof"),
            ("verify.proof other than required", "invalid", "unsupported-proof"),
        ):
            with self.subTest(request=request):
                data = json.loads(trial.INVENTORY.read_text())
                row = data["outcomes"].get(request)
                self.assertEqual(row, {"status": status, "exit": 2, "code": code})
                row["code"] = "proof-inconclusive"
                trial.check_guide(data, trial.render_guide(data))
                with self.assertRaisesRegex(ValueError, request):
                    trial.check(data)

    def test_timeout_is_not_an_unsupported_proof(self):
        self.inventory["outcomes"]["replay timeout"]["code"] = "unsupported-proof"
        with self.assertRaisesRegex(ValueError, "replay timeout"):
            trial.check(self.inventory)

    def test_limit_diagnostic_distinguishes_invalid_request_from_exhaustion(self):
        for request, status, wrong in (
            ("multi-file replay", "invalid", "incomplete"),
            ("check arithmetic budget exhausted", "incomplete", "invalid"),
        ):
            with self.subTest(request=request):
                data = json.loads(trial.INVENTORY.read_text())
                row = data["outcomes"].get(request)
                self.assertEqual(row, {"status": status, "exit": 2, "code": "unsupported-limit"})
                row["status"] = wrong
                with self.assertRaisesRegex(ValueError, request):
                    trial.check(data)

    def test_hash_failures_depend_on_the_phase_and_cause(self):
        for request, status, exit_status, code in (
            ("runtime missing or unexecutable sha256sum", "incomplete", 2, "missing-dependency"),
            ("runtime hash timeout", "incomplete", 2, "proof-incomplete"),
            ("runtime other hash error", "incomplete", 2, "proof-incomplete"),
            ("prove inline missing sha256sum", "incomplete", 2, "missing-dependency"),
            ("prove inline hash error", "incomplete", 2, "incomplete"),
            ("prove inline hash timeout", "incomplete", 2, "proof-incomplete"),
            ("replay missing sha256sum", "incomplete", 1, "missing-dependency"),
            ("replay hash timeout before deadline", "incomplete", 1, "proof-incomplete"),
            ("replay hash error before deadline", "failed", 1, None),
        ):
            with self.subTest(request=request):
                data = json.loads(trial.INVENTORY.read_text())
                row = data["outcomes"].get(request)
                self.assertIsNotNone(row)
                self.assertEqual((row["status"], row["exit"], row.get("code")), (status, exit_status, code))
                if request.startswith("replay"):
                    self.assertEqual(row["certificate_replay"], "failed")
                    row["certificate_replay"] = "passed"
                else:
                    row["code"] = "proof-inconclusive"
                trial.check_guide(data, trial.render_guide(data))
                with self.assertRaisesRegex(ValueError, request):
                    trial.check(data)

    def test_version_timeout_precedes_inline_solver_checks(self):
        timeout = self.inventory["outcomes"]["prove Z3 version timeout"]
        self.assertEqual(timeout, {"status": "incomplete", "exit": 2, "code": "proof-incomplete"})
        timeout["code"] = "proof-inconclusive"
        with self.assertRaisesRegex(ValueError, "version timeout"):
            trial.check(self.inventory)

    def test_outcomes_distinguish_refusal_from_incomplete_and_failed_checks(self):
        for request, field, wrong in (
            ("exhaustive domain above 65536", "status", "invalid"),
            ("unsupported exhaustive domain", "function_status", "failed"),
            ("unsupported exhaustive domain", "code", "unsupported-domain"),
            ("unsupported exhaustive domain", "exit", 2),
            ("Boolean translation input", "exit", 1),
            ("Boolean translation input", "status", "failed"),
            ("valid translation refusal", "exit", 1),
            ("valid translation refusal", "translation_validation", "failed"),
            ("malformed translation refusal", "status", "invalid"),
            ("malformed translation refusal", "code", "unsupported-proof"),
            ("malformed translation refusal", "translation_validation", "unsupported"),
            ("translation timeout", "status", "failed"),
            ("build missing C compiler or Node.js", "status", "failed"),
            ("unsupported replay function", "status", "failed"),
            ("replay timeout", "status", "failed"),
            ("replay missing sha256sum", "exit", True),
            ("replay missing sha256sum", "code", "proof-incomplete"),
            ("replay hash timeout before deadline", "status", "failed"),
            ("prove inline hash timeout", "code", "incomplete"),
            ("replay hash error before deadline", "code", "missing-dependency"),
            ("string content reasoning", "status", "incomplete"),
            ("prove modular timeout or unknown", "code", "proof-inconclusive"),
            ("prove missing Z3", "status", "invalid"),
            ("runtime --json", "status", "incomplete"),
            ("runtime hash timeout", "exit", 1),
            ("runtime model extraction failure", "status", "failed"),
        ):
            with self.subTest(request=request, field=field):
                data = json.loads(trial.INVENTORY.read_text())
                data["outcomes"][request][field] = wrong
                with self.assertRaisesRegex(ValueError, request):
                    trial.check(data)

    def test_refusals_cannot_change_diagnostic_categories(self):
        for code, request in (
            ("unsupported-proof", "baseline --modular"),
            ("unsupported-proof", "obligation --generate"),
            ("unsupported-proof", "obligation --check"),
            ("unsupported-emit", "prove --emit"),
            ("unsupported-proof", "verify --modular"),
            ("unsupported-proof", "verify.proof other than required"),
            ("unsupported-proof", "runtime verification without obligations"),
            ("unsupported-proof", "Boolean translation input"),
            ("unsupported-backend", "native object c"),
            ("unsupported-target", "both"),
            ("unsupported-emit", "runtime module with --verify or --backend"),
            ("unsupported-limit", "multi-file replay"),
        ):
            with self.subTest(request=request):
                data = json.loads(trial.INVENTORY.read_text())
                data["unsupported"][code].remove(request)
                data["unsupported"]["unsupported-option"].append(request)
                with self.assertRaisesRegex(ValueError, request):
                    trial.check(data)

    def test_project_build_cannot_drop_the_solver(self):
        self.inventory["operations"]["build --source FILE --out DIR"]["requires"].remove("Z3")
        with self.assertRaisesRegex(ValueError, "Z3"):
            trial.check(self.inventory)

    def test_prerequisites_depend_on_the_request(self):
        for section, request, requires in (
            ("operations", "verify [PATH]", ["Z3"]),
            ("operations", "prove SOURCE", ["Z3", "sha256sum for JSON and witness hashes"]),
            ("routes", "wasm module c", ["Clang with Wasm multivalue", "Node.js"]),
            ("build_checks", "--require-replay FILE", ["sha256sum"]),
        ):
            with self.subTest(request=request):
                data = json.loads(trial.INVENTORY.read_text())
                data[section][request]["requires"] = requires
                with self.assertRaisesRegex(ValueError, "requires"):
                    trial.check(data)

    def test_guide_cannot_change_types_example_to_exhaustive(self):
        stale = trial.GUIDE.read_text().replace("--edition 1 --json", "--json", 1)
        with self.assertRaisesRegex(ValueError, "stale"):
            trial.check_guide(self.inventory, stale)

    def test_intro_cannot_overstate_verification_with_unchanged_commands(self):
        guide = trial.GUIDE.read_text()
        for stale in (
            guide.replace("checks types", "proves every contract"),
            guide.replace("does not verify generated code", "verifies generated code"),
            guide.replace(trial.HEADING, "All builds prove executable correctness.\n\n" + trial.HEADING),
        ):
            with self.assertRaisesRegex(ValueError, "stale"):
                trial.check_guide(self.inventory, stale)

    def test_guide_distinguishes_project_documents_from_stream_events(self):
        guide = trial.GUIDE.read_text()
        self.assertIn("`results[].diagnostic.code`", guide)
        self.assertIn("`result.diagnostic.code`", guide)
