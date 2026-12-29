import json
import unittest

import check_trial_capabilities as trial


class TrialCapabilities(unittest.TestCase):
    def setUp(self):
        self.inventory = json.loads(trial.INVENTORY.read_text())

    def test_reviewed_inventory(self):
        trial.check(self.inventory)
        trial.check_guide(self.inventory, trial.GUIDE.read_text())

    def test_project_verification_cannot_substitute_for_file_coverage(self):
        del self.inventory["operations"]["check FILE"]
        with self.assertRaisesRegex(ValueError, "check FILE"):
            trial.check(self.inventory)

    def test_reference_wasm_backend_is_not_an_installed_route(self):
        self.inventory["routes"]["wasm module wasm"] = self.inventory["routes"]["wasm module c"]
        with self.assertRaisesRegex(ValueError, "wasm module wasm"):
            trial.check(self.inventory)

    def test_versioned_check_needs_its_own_rejection(self):
        self.inventory["unsupported"]["unsupported-option"].remove("--cli-version 2 check")
        with self.assertRaisesRegex(ValueError, "--cli-version 2 check"):
            trial.check(self.inventory)

    def test_guide_cannot_advertise_an_unavailable_route(self):
        stale = trial.GUIDE.read_text() + "\n`native exe llvm` is available.\n"
        with self.assertRaisesRegex(ValueError, "stale"):
            trial.check_guide(self.inventory, stale)

    def test_stronger_proof_cannot_be_advertised_as_an_ordinary_request(self):
        operations = self.inventory["operations"]
        operations["verify [PATH] --modular"] = dict(operations["verify [PATH]"], formats=["human"])
        with self.assertRaisesRegex(ValueError, "modular"):
            trial.check(self.inventory)

    def test_timeout_is_not_an_unsupported_proof(self):
        self.inventory["outcomes"]["replay timeout"]["code"] = "unsupported-proof"
        with self.assertRaisesRegex(ValueError, "replay timeout"):
            trial.check(self.inventory)

    def test_project_build_cannot_drop_the_solver(self):
        self.inventory["operations"]["build --source FILE --out DIR"]["requires"].remove("Z3")
        with self.assertRaisesRegex(ValueError, "Z3"):
            trial.check(self.inventory)

    def test_guide_cannot_change_types_example_to_exhaustive(self):
        stale = trial.GUIDE.read_text().replace("--edition 1 --json", "--json", 1)
        with self.assertRaisesRegex(ValueError, "stale"):
            trial.check_guide(self.inventory, stale)
