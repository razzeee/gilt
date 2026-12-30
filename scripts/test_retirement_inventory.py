import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

with patch.object(sys, "path", [str(Path(__file__).parent), *sys.path]):
    import retirement_inventory as scope


class Production(unittest.TestCase):
    def test_inventory_preserves_both_command_sets(self):
        run = subprocess.run([sys.executable, "scripts/retirement_inventory.py"],
                             text=True, capture_output=True)
        self.assertEqual(run.returncode, 0, run.stderr)
        report = json.loads(run.stdout)
        self.assertEqual(report["baseline"], "01000adfe60274ef00c1a3abb8ef18192904fbb9")
        rows = report["commands"]
        self.assertIn("verify [PATH] --jsonl", rows["production"])
        self.assertIn("native sharedlib llvm", rows["targets"])
        self.assertIn("package publish [PROJECT] --store DIR --json", rows["standalone"])
        self.assertIn("docs [PROJECT] --store DIR --check", rows["standalone"])
        self.assertIn("31", next(row["check"] for name, row in rows["standalone"].items()
                                 if name.startswith("package consumer ")))

    def test_native_consumers_and_ignored_checks_are_required(self):
        report = scope.inventory()
        self.assertIn("tests/runtime_tcp.rs", report["checks"])
        self.assertIn("tests/runtime_store.rs", report["checks"])
        self.assertIn("test_package_publish_approval", report["checks"]["scripts/package_release_cases.py"])
        self.assertEqual(report["checks"]["tests/png.rs"]["pixelflut_client"], "ignored")
        for system in ("linux", "macos", "windows"):
            for arch in ("x86_64", "arm64"):
                self.assertIn(f"{system}-{arch}", report["dependencies"])
        self.assertIn("257", report["commands"]["production"]["check Option<u8> identity"]["check"])
        del report["checks"]["tests/png.rs"]["pixelflut_client"]
        with self.assertRaisesRegex(ValueError, "checks"):
            scope.validate(report)

    def test_archived_trial_sources_are_historical(self):
        with tempfile.TemporaryDirectory() as work:
            root = Path(work)
            archive = root / "evidence/trial"
            archive.mkdir(parents=True)
            (archive / "source.rs").write_text("fn main() {}\n")
            (archive / "replay.py").write_text("command = ['rustc', 'source.rs']\n")
            paths = ["evidence/trial/source.rs", "evidence/trial/replay.py"]
            self.assertEqual(scope.classify(root, paths), dict.fromkeys(paths, "research"))
            self.assertEqual(scope.DEPENDENCIES["research"]["status"], "historical")

    def test_new_build_dependency_and_lost_expectations_block(self):
        with tempfile.TemporaryDirectory() as work:
            root = Path(work)
            (root / "build.sh").write_text("cargo build --locked\n")
            with self.assertRaisesRegex(ValueError, "unclassified.*build.sh"):
                scope.classify(root, ["build.sh"])
        report = scope.inventory()
        del report["commands"]["production"]["runtime FILE --check"]
        with self.assertRaisesRegex(ValueError, "commands"):
            scope.validate(report)
        with patch.object(scope, "commands", return_value=report["commands"]):
            with self.assertRaisesRegex(ValueError, "commands"):
                scope.inventory()

    def test_feature_needs_a_rust_tool_and_independent_regression(self):
        change = dict(kind="feature", need="Recover declarations for incomplete LSP documents.",
                      tool="editor", test="scripts/test_editor.py:test_incomplete")
        with tempfile.TemporaryDirectory() as work:
            root = Path(work)
            (root / "scripts").mkdir()
            test = root / "scripts/test_editor.py"
            test.write_text("import unittest\nclass Editor(unittest.TestCase):\n"
                            "    def test_incomplete(self): self.assertEqual(symbols('fn f('), ['f'])\n")
            with self.assertRaisesRegex(ValueError, "Rust"):
                scope.review(root, "rust", change)
            for key, value in (("tool", "standalone"), ("need", ""), ("test", "scripts/test_editor.py:test_missing")):
                with self.subTest(key=key), self.assertRaises(ValueError):
                    scope.review(root, "bootstrap", dict(change, **{key: value}))
            scope.review(root, "bootstrap", change)

    def test_application_routes_and_manifest_dependencies(self):
        rows = scope.inventory()["commands"]["standalone"]
        self.assertIn("applications", {row["dependency"] for name, row in rows.items()
                                       if name.startswith("build PROJECT --target server")})
        with tempfile.TemporaryDirectory() as work:
            root = Path(work)
            (root / "Cargo.toml").write_text('[dependencies]\nextra = "1"\n')
            (root / "Cargo.lock").write_text('[[package]]\nname = "gilt"\n')
            with self.assertRaisesRegex(ValueError, "extra"):
                scope.crates(root)
