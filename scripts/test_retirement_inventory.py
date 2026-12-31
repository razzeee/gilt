import hashlib
import json
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

with patch.object(sys, "path", [str(Path(__file__).parent), *sys.path]):
    import retirement_inventory as scope


class Production(unittest.TestCase):
    def test_later_source_edits_must_link_to_the_observed_merge(self):
        with tempfile.TemporaryDirectory() as work:
            root = Path(work)
            for folder in ("scripts", "src", "bootstrap"):
                shutil.copytree(scope.ROOT / folder, root / folder)
            shutil.copy(scope.ROOT / "build.rs", root)
            record = root / "scripts/retirement-changes.json"
            history = json.loads(record.read_text())
            paths = [p.relative_to(root).as_posix() for p in root.rglob("*") if p.is_file()]
            transition = scope.FREEZE["sources"]["rust"]
            row = dict(transition, kind="compatibility", need="Keep the command interface.",
                       test="scripts/test_self_host.py:test_driver_help_and_targets")
            history["rust"].insert(0, row)
            record.write_text(json.dumps(history))
            with self.assertRaisesRegex(ValueError, "incomplete rust"):
                scope.changes(root, paths)
            history["rust"].pop(0)
            history["bootstrap"][1]["before"] = "0" * 64
            record.write_text(json.dumps(history))
            with self.assertRaisesRegex(ValueError, "history"):
                scope.changes(root, paths)
            shutil.copy(scope.ROOT / "scripts/retirement-changes.json", record)
            history = json.loads(record.read_text())
            source = root / "src/main.rs"
            source.write_bytes(source.read_bytes() + b"\n")
            with self.assertRaisesRegex(ValueError, "unreviewed rust"):
                scope.changes(root, paths)
            files = {p: hashlib.sha256((root / p).read_bytes()).hexdigest() for p in paths
                     if p == "build.rs" or p.startswith("src/") and p.endswith(".rs")}
            row["before"] = history["rust"][-1]["after"] if history["rust"] else transition["after"]
            row["after"] = hashlib.sha256(json.dumps(files, sort_keys=True).encode()).hexdigest()
            history["rust"].append(row)
            record.write_text(json.dumps(history))
            self.assertEqual(scope.changes(root, paths), history)

    def test_changed_declarations_cannot_hide_behind_frozen_counts(self):
        with tempfile.TemporaryDirectory() as work:
            root = Path(work)
            for folder in ("scripts", "tests", "src"):
                shutil.copytree(scope.ROOT / folder, root / folder)
            frozen = scope.checks(root)
            paths = [p.relative_to(root).as_posix() for p in root.rglob("*.rs")]
            for path, before, after in (
                ("tests/executable_contracts.rs", '#[ignore = "requires Z3"]', ""),
                ("tests/preview.rs", "derived_body_is_not_an_editable_range", "renamed"),
                ("tests/preview.rs", "", "\n#[test]\nfn derived_body_is_not_an_editable_range() {}\n"),
                ("tests/preview.rs", "", "\n#[test]\nfn unlisted() {}\n"),
                ("scripts/test_self_host.py", "test_executable_contract_targets", "renamed"),
                ("scripts/test_self_host.py", "test_native_c_sharedlib", "renamed"),
                ("scripts/test_self_host.py", 'and shutil.which("clang"),', ','),
                ("scripts/test_self_host.py", "", "\nclass Extra:\n    def test_unlisted(self): pass\n"),
            ):
                target = root / path
                original = target.read_text()
                target.write_text(original.replace(before, after) if before else original + after)
                with self.subTest(path=path, after=after), self.assertRaises(ValueError):
                    scope.check_declarations(root, paths, frozen)
                target.write_text(original)

    def test_upstream_cases_are_additive_and_require_the_default_target(self):
        report = scope.inventory()
        cases = report["additional_checks"]
        self.assertEqual(sum(map(len, cases.values())), 67)
        for name in ("test_windows_project", "test_cross_build_expression_locations"):
            self.assertEqual(cases["scripts/test_self_host.py"][name], "required")
        self.assertEqual(cases["scripts/test_self_host.py"]["test_truncated_link_products"],
                         "requires Clang and both cross-linkers")
        for name in ("executable", "object", "code_only_object", "sharedlib", "staticlib_diagnostic", "refusals", "project"):
            self.assertEqual(cases["scripts/test_self_host.py"][f"test_linux_arm64_{name}"], "required")
        self.assertEqual(cases["scripts/test_self_host.py"]["test_linux_arm64_instructions"], "requires Clang")
        for name in ("test_stage_compacts_long_variable_names", "test_macos_targets"):
            self.assertEqual(cases["scripts/test_self_host.py"][name], "required")
        for name in ("project", "direct_executables", "llvm_dylib"):
            self.assertEqual(cases["scripts/test_self_host.py"][f"test_macos_{name}"], "requires macOS cross tools")
        self.assertEqual(cases["scripts/test_self_host.py"]["test_windows_refusals"], "required")
        self.assertEqual(cases["scripts/test_self_host.py"]["test_exhaustive_optional_bool_identity"], "required")
        for name in ("result_bool_identity", "composite_domains", "result_order", "result_limit",
                     "unbounded_string", "decimal_witnesses"):
            self.assertEqual(cases["scripts/test_self_host.py"][f"test_exhaustive_{name}"], "required")
        self.assertNotIn("test_named_review", cases["scripts/test_self_host.py"])
        name = "execution_bounds_and_other_clauses_still_apply"
        self.assertEqual(cases["tests/executable_contracts.rs"][name], "ignored")
        wrong = f"Running tests/preview.rs (preview)\ntest {name} ... ok"
        right = wrong.replace("preview.rs", "executable_contracts.rs")
        with self.assertRaises(ValueError) as failure:
            scope.qualify(report, wrong, right, right)
        self.assertIn(f"default ignored tests/executable_contracts.rs:{name}", str(failure.exception))

    def test_successful_additions_leave_frozen_qualification_counts_unchanged(self):
        report = scope.inventory()
        lines = []
        for group in ("checks", "additional_checks"):
            for path, cases in report[group].items():
                if not path.endswith(".rs"):
                    continue
                parts = path[:-3].split("/")
                if parts[0] == "tests":
                    target = f"tests/{parts[1]}.rs"
                    prefix = parts[2:]
                else:
                    target = "src/main.rs" if parts[1] in ("build", "wasm") else "src/lib.rs"
                    prefix = parts[1:]
                lines.append(f"Running {target} (binary)")
                lines.extend(f"test {'::'.join([*prefix, name])} ... ok" for name in cases)
        log = "\n".join(lines)
        self.assertEqual(scope.qualify(report, log, log, log), {"required": 735, "ignored": 244})
        self.assertEqual(report["freeze"]["status"], "unresolved")

    def test_inherited_feature_is_separate_from_reviewed_changes(self):
        report = scope.inventory()
        freeze = report["freeze"]
        self.assertEqual(freeze["revision"], "697981857a3675f7e191db706c247b02b1979aa5")
        self.assertEqual(freeze["status"], "unresolved")
        for compiler in ("rust", "bootstrap"):
            transition = freeze["sources"].pop(compiler)
            self.assertNotIn(transition["after"], [row["after"] for row in report["changes"][compiler]])
            with self.assertRaisesRegex(ValueError, "freeze"):
                scope.validate(report)
            freeze["sources"][compiler] = transition
        freeze["revision"] = "0" * 40
        with self.assertRaisesRegex(ValueError, "freeze"):
            scope.validate(report)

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
            for name in ("build.sh", "scripts/new-tool", ".github/new.yml.in", ".github/new.yaml.in"):
                (root / name).parent.mkdir(exist_ok=True)
                header = "#!/bin/sh\n" if name.startswith("scripts/") else ""
                (root / name).write_text(header + "cargo build --locked\n")
                with self.subTest(name=name), self.assertRaisesRegex(ValueError, "unclassified.*" + name):
                    scope.classify(root, [name])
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
