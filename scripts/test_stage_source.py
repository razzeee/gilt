import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tarfile
import tempfile
import unittest

from linux_manifest import PACKAGE_FILES, digest, inventory
import stage_source


ROOT = Path(__file__).resolve().parents[1]
HOST = "x86_64-unknown-linux-gnu"


class StageSource(unittest.TestCase):
    def run_in_repo(self, *args, check=True):
        return subprocess.run(args, cwd=self.repo, capture_output=True, text=True, check=check,
                              env=self.env)

    def setUp(self):
        work = tempfile.TemporaryDirectory()
        self.addCleanup(work.cleanup)
        base = Path(work.name)
        self.repo = base / "repo"
        self.repo.mkdir()
        self.env = dict(os.environ, CARGO_HOME=str(base / "cargo"), CARGO_NET_OFFLINE="true",
                        CARGO_TARGET_DIR=str(base / "target"), PYTHONDONTWRITEBYTECODE="1")
        if f"host: {HOST}" not in self.run_in_repo("rustc", "-vV").stdout.splitlines():
            self.skipTest(f"requires {HOST}")
        notice = base / "share/doc/rust/COPYRIGHT-library.html"
        notice.parent.mkdir(parents=True)
        notice.write_text("fixture runtime notice")
        rustc = base / "rustc"
        rustc.write_text('#!/bin/sh\nif [ "$*" = "--print sysroot" ]; then dirname "$0"; '
                         'else exec "$REAL_RUSTC" "$@"; fi\n')
        rustc.chmod(0o755)
        self.env.update(REAL_RUSTC=shutil.which("rustc"), PATH=f"{base}:{os.environ['PATH']}")
        sources = (ROOT / "scripts/compiler-sources.txt").read_text().splitlines()
        for name in sources + ["build.rs", "LICENSE", "scripts/package-linux.sh", "scripts/linux_manifest.py",
                               "scripts/linux_notices.py", "scripts/verify_linux.py", "examples/unions.gilt",
                               "skills/gilt/SKILL.md"]:
            path = self.repo / name
            path.parent.mkdir(parents=True, exist_ok=True)
            shutil.copy(ROOT / name, path)
        (self.repo / "Cargo.toml").write_text(
            '[package]\nname="gilt"\nversion="1.2.3"\nlicense="GPL-3.0-only"\nedition="2024"\n')
        (self.repo / "evidence").write_text("private trial")
        self.run_in_repo("cargo", "generate-lockfile", "--offline")
        self.run_in_repo("git", "init")
        self.run_in_repo("git", "add", ".")
        self.run_in_repo("git", "-c", "user.name=Test", "-c", "user.email=test@example.org",
                         "commit", "-m", "fixture")
        package = base / f"gilt-1.2.3-{HOST}"
        (package / "bootstrap").mkdir(parents=True)
        (package / "bootstrap").chmod(0o755)
        for name in PACKAGE_FILES - {"licenses.txt", "COPYRIGHT-library.html", "LICENSE"}:
            path = package / name
            if name == "gilt":
                path.write_bytes(b"fixture")
                path.chmod(0o755)
            elif name == "unions.gilt":
                shutil.copy(self.repo / "examples" / name, path)
            else:
                source = self.repo / name
                shutil.copy(source if source.exists() else self.repo / "src" / path.name, path)
        self.run_in_repo(sys.executable, "scripts/linux_notices.py", "write", package)
        for name in PACKAGE_FILES - {"gilt", "bootstrap/gilt"}:
            (package / name).chmod(0o644)
        self.archive = base / f"{package.name}.tar.gz"
        entries = inventory(package, writing=True)
        with tarfile.open(self.archive, "w:gz") as tar:
            for name in entries:
                tar.add(package / name, arcname=f"{package.name}/{name}", recursive=False)
        self.manifest = Path(f"{self.archive}.json")
        self.manifest.write_text(json.dumps({
            "name": "gilt", "version": "1.2.3", "host": HOST, "entries": entries,
            "revision": self.run_in_repo("git", "rev-parse", "HEAD").stdout.strip(),
            "archive_sha256": digest(self.archive), "lock_sha256": digest(self.repo / "Cargo.lock"),
            "rustc": self.run_in_repo("rustc", "--version").stdout.strip(),
            "cargo": self.run_in_repo("cargo", "--version").stdout.strip(), "cargo_features": [],
        }))
        self.output = base / "source"

    def stage(self, *args):
        return self.run_in_repo(sys.executable, ROOT / "scripts/stage_source.py", self.archive,
                                self.output, *args, check=False)

    def test_stage_exact_sources(self):
        result = self.stage()
        self.assertEqual(result.returncode, 0, result.stderr)
        report = json.loads((self.output / "SOURCE.json").read_bytes())
        self.assertEqual(report["archive_sha256"], digest(self.archive))
        self.assertEqual(report["manifest_sha256"], digest(self.manifest))
        for name in ("LICENSE", "src/main.rs", "src/native_strings.h", "bootstrap/scan.in",
                     "bootstrap/generate.py", "scripts/verify_linux.py", "skills/gilt/SKILL.md"):
            self.assertEqual(digest(self.output / name), digest(self.repo / name))
        self.assertTrue(os.access(self.output / "bootstrap/gilt", os.X_OK))
        self.assertFalse((self.output / "evidence").exists())
        self.assertFalse((self.output / ".git").exists())

    def test_check_rejects_rewritten_inventory_and_links(self):
        result = self.stage()
        self.assertEqual(result.returncode, 0, result.stderr)
        result = self.stage("--check")
        self.assertEqual(result.returncode, 0, result.stderr)
        source = self.output / "src/main.rs"
        source.unlink()
        source.symlink_to(self.repo / "src/main.rs")
        result = self.stage("--check")
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("main.rs", result.stderr)
        source.unlink()
        report = self.output / "SOURCE.json"
        data = json.loads(report.read_bytes())
        del data["files"]["src/main.rs"]
        report.write_text(json.dumps(data))
        result = self.stage("--check")
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("main.rs", result.stderr)

    def test_rejects_bad_inputs_without_output(self):
        original = self.manifest.read_bytes()
        for field in ("revision", "archive_sha256", "lock_sha256"):
            manifest = json.loads(original)
            manifest[field] = "0" * 64
            self.manifest.write_text(json.dumps(manifest))
            result = self.stage()
            self.assertNotEqual(result.returncode, 0)
            self.assertIn(field, result.stderr)
        self.manifest.write_text("{")
        self.assertNotEqual(self.stage().returncode, 0)
        self.manifest.write_bytes(b'{"revision":"other",' + original[1:])
        self.assertIn("Duplicate JSON field", self.stage().stderr)
        self.manifest.unlink()
        self.assertNotEqual(self.stage().returncode, 0)
        self.manifest.write_bytes(original)
        (self.repo / "src/main.rs").write_text("dirty")
        self.assertIn("clean checkout", self.stage().stderr)
        self.assertFalse(self.output.exists())

    def test_committed_private_path_is_not_staged(self):
        (self.repo / "src/main.rs").write_text('const PATH: &str = "/home/person/work";')
        self.run_in_repo("git", "-c", "user.name=Test", "-c", "user.email=test@example.org",
                         "commit", "-am", "embed private path")
        manifest = json.loads(self.manifest.read_bytes())
        manifest["revision"] = self.run_in_repo("git", "rev-parse", "HEAD").stdout.strip()
        self.manifest.write_text(json.dumps(manifest))
        result = self.stage()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("src/main.rs", result.stderr)
        self.assertFalse(self.output.exists())

    def test_vendor_must_match_lock_and_notice_bytes(self):
        crate = self.output / "crates/demo-1.0.0"
        crate.mkdir(parents=True)
        (self.output / "Cargo.lock").write_text(
            '[[package]]\nname="gilt"\nversion="1.2.3"\n[[package]]\nname="demo"\n'
            'version="1.0.0"\nsource="registry+https://github.com/rust-lang/crates.io-index"\n'
            f'checksum="{"a" * 64}"\n')
        (crate / "LICENSE").write_text("grant")
        (crate / "Cargo.toml").write_text('[package]\nname="demo"\nversion="1.0.1"\nlicense="MIT"')

        def checksums():
            (crate / ".cargo-checksum.json").write_text(json.dumps({
                "package": "a" * 64, "files": {
                    path: digest(crate / path) for path in ("LICENSE", "Cargo.toml")
                },
            }))

        checksums()
        with self.assertRaisesRegex(ValueError, "version"):
            stage_source.verify_vendor(self.output)
        (crate / "Cargo.toml").write_text('[package]\nname="demo"\nversion="1.0.0"\nlicense="MIT"')
        checksums()
        self.assertIn("demo-1.0.0", stage_source.verify_vendor(self.output))
        (crate / "LICENSE").write_text("changed")
        with self.assertRaisesRegex(ValueError, "LICENSE"):
            stage_source.verify_vendor(self.output)
        shutil.rmtree(crate)
        with self.assertRaisesRegex(ValueError, "demo"):
            stage_source.verify_vendor(self.output)
