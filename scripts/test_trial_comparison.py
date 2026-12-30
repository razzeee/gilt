import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest
from types import SimpleNamespace
from unittest.mock import patch

import compare_installed
from installed_builds import stage_digest
from linux_manifest import digest
import trial_comparison
import trial_stages


def copy_trial_checkout(checkout):
    source = Path(__file__).resolve().parents[1]
    paths = subprocess.check_output(["git", "ls-files", "scripts", "bootstrap", "VERSION",
                                     "skills/gilt-standalone/SKILL.md"], cwd=source, text=True)
    for path in paths.splitlines():
        target = checkout / path
        target.parent.mkdir(parents=True, exist_ok=True)
        shutil.copy(source / path, target)


class TrialComparison(unittest.TestCase):
    def setUp(self):
        work = tempfile.TemporaryDirectory()
        self.addCleanup(work.cleanup)
        self.checkout = Path(work.name)
        copy_trial_checkout(self.checkout)
        self.git("init", "-q")
        self.git("add", ".")
        self.git("-c", "user.name=Test", "-c", "user.email=test@example.org",
                 "commit", "--no-gpg-sign", "-qm", "Fixture")
        self.revision = self.git("rev-parse", "HEAD")
        scripts = patch.object(trial_stages, "SCRIPTS", self.checkout / "scripts")
        scripts.start()
        self.addCleanup(scripts.stop)

    def git(self, *args):
        return subprocess.check_output(["git", *args], cwd=self.checkout, text=True).strip()

    def test_revision_requires_clean_tracked_inputs(self):
        trial_stages.check_revision(self.revision)
        path = self.checkout / "bootstrap/compiler.in"
        path.write_text("changed")
        with self.assertRaisesRegex(ValueError, "tracked"):
            trial_stages.check_revision(self.revision)
        self.git("add", "bootstrap/compiler.in")
        with self.assertRaisesRegex(ValueError, "tracked"):
            trial_stages.check_revision(self.revision)

    def test_revision_checks_offline_expectations_even_if_git_ignores_edits(self):
        for name in ("VERSION", "skills/gilt-standalone/SKILL.md"):
            self.git("update-index", "--assume-unchanged", name)
            path = self.checkout / name
            original = path.read_bytes()
            path.write_text("changed")
            with self.assertRaisesRegex(ValueError, name):
                trial_stages.check_revision(self.revision)
            path.write_bytes(original)

    def test_revision_checks_runner_bytes_even_if_git_ignores_edits(self):
        self.git("update-index", "--assume-unchanged", "scripts/compare_installed.py")
        (trial_stages.SCRIPTS / "compare_installed.py").write_text("changed")
        with self.assertRaisesRegex(ValueError, "compare_installed.py"):
            trial_stages.check_revision(self.revision)

    def test_revision_must_include_comparison_dependencies(self):
        self.git("rm", "-q", "scripts/installed_workflows.py")
        self.git("-c", "user.name=Test", "-c", "user.email=test@example.org",
                 "commit", "--no-gpg-sign", "-qm", "Remove workflow definitions")
        with self.assertRaisesRegex(ValueError, "missing tracked"):
            trial_stages.check_revision(self.git("rev-parse", "HEAD"))

    def test_ignored_package_cannot_shadow_runner_imports(self):
        for module in ("installed_builds", "trial_stages"):
            shadow = trial_stages.SCRIPTS / module
            shadow.mkdir()
            (shadow / "__init__.py").write_text("raise RuntimeError('shadow imported')")
        (self.checkout / ".git/info/exclude").write_text("scripts/*/\n")
        for script in ("trial_stages.py", "trial_comparison.py"):
            flags = (["--allowed-signers", "allowed"] if script == "trial_stages.py" else
                     ["--reference", "ref", "--sha256", "0", "--previous-build", "build",
                      "--previous-build-sha256", "0", "--receipt", "receipt", "--receipt-sha256", "0"])
            result = subprocess.run([sys.executable, "-I", "-S", trial_stages.SCRIPTS / script,
                                     "archive", "--revision", self.revision, "--out", "out", *flags],
                                    capture_output=True, text=True)
            self.assertEqual(result.returncode, 2, result.stderr)
            self.assertIn("untracked script input", result.stderr)
            self.assertNotIn("shadow imported", result.stderr)

    def test_script_directory_cannot_shadow_standard_library(self):
        (trial_stages.SCRIPTS / "json.py").write_text("raise RuntimeError('shadow imported')")
        for script in ("trial_stages.py", "trial_comparison.py"):
            result = subprocess.run([sys.executable, trial_stages.SCRIPTS / script, "--help"],
                                    capture_output=True, text=True)
            self.assertEqual(result.returncode, 0, result.stderr)

    def test_substituted_previous_compiler_or_build_record_stops_collection(self):
        with tempfile.TemporaryDirectory() as work:
            root = Path(work)
            compiler = root / "previous"
            compiler.write_bytes(b"approved")
            compiler.chmod(0o700)
            record = root / "build.json"
            build = dict(revision="1" * 40, compiler_sha256=digest(compiler))
            record.write_text(json.dumps(build))
            args = SimpleNamespace(previous_build=record, previous_build_sha256=digest(record),
                                   reference=Path("/bin/false"), sha256=compare_installed.PRODUCTION_SHA256,
                                   revision=self.revision, out=root / "reports")
            with patch.dict(os.environ, GILT_PREVIOUS_COMPILER=str(compiler)):
                compiler.write_bytes(b"substitute")
                with self.assertRaisesRegex(ValueError, "previous compiler SHA-256"):
                    trial_comparison.collect(args)
                record.write_text(json.dumps(dict(build, compiler_sha256=digest(compiler))))
                with self.assertRaisesRegex(ValueError, "previous build SHA-256"):
                    trial_comparison.collect(args)
            self.assertFalse(args.out.exists())

    def test_unsigned_input_cannot_produce_a_receipt(self):
        with tempfile.TemporaryDirectory() as work:
            root = Path(work)
            archive = root / "trial.tar.gz"
            for suffix in ("", ".json", ".json.sig"):
                Path(f"{archive}{suffix}").write_text("invalid")
            signers = root / "allowed"
            signers.touch()
            revision = self.revision
            result = subprocess.run([
                sys.executable, trial_stages.SCRIPTS / "trial_stages.py", archive, "--revision", revision,
                "--allowed-signers", signers, "--out", root / "job",
            ], capture_output=True, text=True)
            self.assertEqual(result.returncode, 2, result.stderr)
            self.assertIn("signature verification failed", result.stderr)
            self.assertFalse((root / "job/stages.json").exists())

    def test_requires_previous_compiler_before_reading_candidate(self):
        with tempfile.TemporaryDirectory() as work:
            root = Path(work)
            (root / "compiler").touch()
            for value in ("", str(root), str(root / "missing"), str(root / "compiler")):
                result = subprocess.run([
                    sys.executable, trial_stages.SCRIPTS / "trial_comparison.py", root / "archive",
                    "--reference", "/bin/false", "--sha256", compare_installed.PRODUCTION_SHA256,
                    "--previous-build", root / "missing", "--previous-build-sha256", "0" * 64,
                    "--revision", self.revision, "--receipt", root / "missing",
                    "--receipt-sha256", "0" * 64, "--out", root / "reports",
                ], env=dict(os.environ, GILT_PREVIOUS_COMPILER=value), capture_output=True, text=True)
                self.assertEqual(result.returncode, 2)
                self.assertIn("GILT_PREVIOUS_COMPILER", result.stderr)
                self.assertFalse((root / "reports").exists())

    def test_trial_rejects_local_reference_before_creating_evidence(self):
        with tempfile.TemporaryDirectory() as work:
            root = Path(work)
            output = root / "reports"
            binary = Path("/bin/false")
            record = root / "build.json"
            record.write_text(json.dumps(dict(revision="1" * 40, compiler_sha256=digest(binary))))
            pinned = "638931288c89ede46b7f767a7728421ce7565f605b08a93ea67085fbf04b2a52"
            self.assertEqual(compare_installed.PRODUCTION_SHA256, pinned)
            for expected in (digest(binary), pinned):
                result = subprocess.run([
                    sys.executable, trial_stages.SCRIPTS / "trial_comparison.py", root / "archive",
                    "--reference", binary, "--sha256", expected, "--revision", self.revision,
                    "--previous-build", record, "--previous-build-sha256", digest(record),
                    "--receipt", root / "missing", "--receipt-sha256", "0" * 64, "--out", output,
                ], env=dict(os.environ, GILT_PREVIOUS_COMPILER=str(binary)), capture_output=True, text=True)
                self.assertEqual(result.returncode, 2)
                self.assertIn("production SHA-256 mismatch", result.stderr)
                self.assertFalse(output.exists())

    def test_local_digest_cannot_identify_historical_production(self):
        with tempfile.TemporaryDirectory() as work:
            output = Path(work) / "report.json"
            binary = Path("/bin/false")
            local = digest(binary)
            command = [sys.executable, Path(__file__).with_name("compare_installed.py"),
                       binary, binary, "--sha256", local, "--out", output]
            result = subprocess.run(command, capture_output=True, text=True)
            self.assertEqual(result.returncode, 2, result.stderr)
            self.assertFalse(output.exists())
            result = subprocess.run([*command, "--current-checkout"], capture_output=True, text=True)
            self.assertEqual(result.returncode, 1, result.stderr)
            report = json.loads(output.read_bytes())
            self.assertEqual(report["reference_kind"], "current_checkout")
            self.assertIsNone(report["production_revision"])
            self.assertEqual(report["production_sha256"], local)
            decision = subprocess.run([sys.executable, Path(__file__).with_name("linux_default.py"),
                                       work, "--sha256", local], capture_output=True, text=True)
            self.assertEqual(decision.returncode, 2)
            self.assertIn("production SHA-256 mismatch", decision.stderr)

    def test_candidate_requires_both_recorded_installations(self):
        with tempfile.TemporaryDirectory() as work:
            root = Path(work).resolve()
            archive = root / "trial.tar.gz"
            archive.write_bytes(b"candidate")
            revision = self.revision
            identity = dict(host="x86_64-unknown-linux-gnu", revision=revision,
                            archive_sha256=digest(archive))
            manifest = Path(f"{archive}.json")
            manifest.write_text(json.dumps(identity))
            routes = {}
            for name in ("c", "direct"):
                stage = root / name
                stage.mkdir()
                for extra in ("rebuild", "preview", "editor", "modular"):
                    (stage / extra).write_text(name)
                for component in ("gilt-driver driver compiler scan pure elf lower scalar.h scalar.mjs "
                                  "scalar.smt2 baseline native_io.c runtime.c project samples response "
                                  "report projects").split():
                    (stage / component).write_text(name)
                driver = stage / "gilt-driver"
                driver.chmod(0o700)
                routes[name] = dict(backend=name, driver=str(driver), stage_sha256=stage_digest(stage),
                                    installation_sha256=trial_stages.installation_digest(stage))
            receipt = root / "stages.json"
            receipt.write_text(json.dumps(dict(identity, manifest_sha256=digest(manifest), stages=routes)))
            inputs = archive, revision, receipt, digest(receipt)
            with self.assertRaisesRegex(ValueError, "construction"):
                trial_comparison.candidate(*inputs)
            signature = Path(f"{archive}.json.sig")
            signature.write_bytes(b"fixture")
            (root / "allowed-signers").touch()
            commands = trial_stages.construction(root, archive, revision)
            identity.update(construction=commands)
            receipt.write_text(json.dumps(dict(identity, manifest_sha256=digest(manifest), stages=routes)))
            inputs = archive, revision, receipt, digest(receipt)
            self.assertEqual(trial_comparison.candidate(*inputs)["stages"], routes)
            for path in (signature, root / "allowed-signers"):
                original = path.read_bytes()
                path.write_bytes(b"changed")
                with self.assertRaisesRegex(ValueError, "construction"):
                    trial_comparison.candidate(*inputs)
                path.write_bytes(original)
            for command in (commands["verify"], commands["rebuild"]["direct"]):
                last = command.pop()
                receipt.write_text(json.dumps(dict(identity, manifest_sha256=digest(manifest), stages=routes)))
                with self.assertRaisesRegex(ValueError, "construction"):
                    trial_comparison.candidate(archive, revision, receipt, digest(receipt))
                command.append(last)
            receipt.write_text(json.dumps(dict(identity, manifest_sha256=digest(manifest), stages=routes)))
            for extra in ("rebuild", "preview", "editor", "modular"):
                path = root / "c" / extra
                path.write_text("changed")
                with self.assertRaisesRegex(ValueError, "stage"):
                    trial_comparison.candidate(*inputs)
                path.write_text("c")
            for entry in (root / "c", root / "c/preview"):
                mode = entry.stat().st_mode
                entry.chmod(mode ^ 0o010)
                with self.assertRaisesRegex(ValueError, "stage"):
                    trial_comparison.candidate(*inputs)
                entry.chmod(mode)
            path = root / "c/modular"
            path.unlink()
            path.symlink_to("editor")
            with self.assertRaisesRegex(ValueError, "regular"):
                trial_comparison.candidate(*inputs)
            path.unlink()
            path.write_text("c")
            (root / "c/.hidden").touch()
            with self.assertRaisesRegex(ValueError, "stage"):
                trial_comparison.candidate(*inputs)
            (root / "c/.hidden").unlink()
            original = receipt.read_bytes()
            reused = dict(routes, direct=dict(routes["c"], backend="direct"))
            receipt.write_text(json.dumps(dict(identity, manifest_sha256=digest(manifest), stages=reused)))
            with self.assertRaisesRegex(ValueError, "reused"):
                trial_comparison.candidate(archive, revision, receipt, digest(receipt))
            receipt.write_bytes(original)
            with self.assertRaisesRegex(ValueError, "revision"):
                trial_comparison.candidate(archive, "0" * 40, receipt, digest(receipt))
            with self.assertRaisesRegex(ValueError, "receipt"):
                trial_comparison.candidate(archive, revision, receipt, "0" * 64)
            original_manifest = manifest.read_bytes()
            manifest.write_bytes(original_manifest + b"\n")
            with self.assertRaisesRegex(ValueError, "manifest"):
                trial_comparison.candidate(*inputs)
            manifest.write_bytes(original_manifest)
            archive.write_bytes(b"other")
            with self.assertRaisesRegex(ValueError, "archive"):
                trial_comparison.candidate(*inputs)
            archive.write_bytes(b"candidate")
            (root / "c/gilt").symlink_to("missing")
            with self.assertRaisesRegex(ValueError, "shell"):
                trial_comparison.candidate(*inputs)
            (root / "c/gilt").unlink()
            (root / "c").rename(root / "old")
            with self.assertRaises((ValueError, FileNotFoundError)):
                trial_comparison.candidate(*inputs)
            (root / "direct").rename(root / "c")
            (root / "old").rename(root / "direct")
            with self.assertRaisesRegex(ValueError, "stage"):
                trial_comparison.candidate(*inputs)
