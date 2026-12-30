import hashlib
import io
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tarfile
import tempfile
import unittest

from linux_manifest import digest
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
                               "skills/gilt/SKILL.md", "scripts/compiler_version.py"]:
            path = self.repo / name
            path.parent.mkdir(parents=True, exist_ok=True)
            shutil.copy(ROOT / name, path)
        (self.repo / "VERSION").write_text("2027.2.3\n")
        (self.repo / "Cargo.toml").write_text(
            '[package]\nname="gilt"\nversion="2027.2.3"\nlicense="GPL-3.0-only"\nedition="2024"\n'
            'autolib=false\n[profile.release]\npanic="abort"\n')
        (self.repo / "src/main.rs").write_text(
            '#![no_std]\n#![no_main]\n#[link(name="c")]\n'
            'unsafe extern "C" { fn puts(s: *const u8) -> i32; }\n'
            '#[panic_handler] fn panic(_: &core::panic::PanicInfo) -> ! { loop {} }\n'
            '#[unsafe(no_mangle)] pub extern "C" fn main() -> i32 {\n'
            '    unsafe { puts(b"gilt 2027.2.3\\0".as_ptr()); } 0\n}\n')
        (self.repo / "evidence").write_text("private trial")
        self.run_in_repo("git", "init")
        self.package()

    def package(self):
        base = self.repo.parent
        self.run_in_repo("cargo", "generate-lockfile", "--offline")
        self.run_in_repo("git", "add", ".")
        self.run_in_repo("git", "-c", "user.name=Test", "-c", "user.email=test@example.org",
                         "commit", "-m", "fixture")
        result = self.run_in_repo("bash", "scripts/package-linux.sh", base / "dist", check=False)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.archive = base / "dist" / f"gilt-2027.2.3-{HOST}.tar.gz"
        self.manifest = Path(f"{self.archive}.json")
        self.output = base / "source"

    def replace_member(self, name):
        data = b"fixture"
        with tarfile.open(fileobj=io.BytesIO(self.archive.read_bytes())) as old, \
                tarfile.open(self.archive, "w:gz") as tar:
            for entry in old:
                if entry.name.partition("/")[2] == name:
                    entry.size = len(data)
                    tar.addfile(entry, io.BytesIO(data))
                else:
                    tar.addfile(entry, old.extractfile(entry))
        manifest = json.loads(self.manifest.read_bytes())
        manifest["entries"][name].update(size=len(data), sha256=hashlib.sha256(data).hexdigest())
        manifest["archive_sha256"] = digest(self.archive)
        self.manifest.write_text(json.dumps(manifest))

    def stage(self, *args, umask=-1):
        return subprocess.run([sys.executable, ROOT / "scripts/stage_source.py", self.archive,
                               self.output, *args], cwd=self.repo, capture_output=True, text=True,
                              env=self.env, umask=umask)

    def test_directory_modes_are_reproducible(self):
        reports = []
        for mode, mask in ((0o755, 0o022), (0o2775, 0o077)):
            parent = self.repo.parent / str(mode)
            parent.mkdir()
            parent.chmod(mode)
            self.output = parent / "source"
            result = self.stage(umask=mask)
            self.assertEqual(result.returncode, 0, result.stderr)
            reports.append((self.output / "SOURCE.json").read_bytes())
        self.assertEqual(*reports)
        for path in [self.output, *self.output.rglob("*")]:
            if path.is_dir():
                self.assertEqual(path.stat().st_mode & 0o7777, 0o755, path)
        (self.output / "src").chmod(0o2775)
        self.assertIn("src: staged source mismatch", self.stage("--check").stderr)

    def test_stage_exact_sources(self):
        result = self.stage()
        self.assertEqual(result.returncode, 0, result.stderr)
        report = json.loads((self.output / "SOURCE.json").read_bytes())
        self.assertEqual(report["archive_sha256"], digest(self.archive))
        self.assertEqual(report["manifest_sha256"], digest(self.manifest))
        for name in ("VERSION", "scripts/compiler_version.py", "LICENSE", "src/main.rs",
                     "src/native_strings.h", "src/runtime/http.c", "src/web/json.js", "bootstrap/scan.in",
                     "bootstrap/generate.py", "scripts/verify_linux.py", "skills/gilt/SKILL.md"):
            self.assertEqual(digest(self.output / name), digest(self.repo / name))
        self.assertTrue(os.access(self.output / "bootstrap/gilt", os.X_OK))
        self.assertFalse((self.output / "evidence").exists())
        self.assertFalse((self.output / ".git").exists())

    def test_requires_complete_manifest(self):
        original = self.manifest.read_bytes()
        for field in ("runtime", "prerequisites"):
            for value in (None, {}):
                with self.subTest(field=field, value=value):
                    manifest = json.loads(original)
                    if value is None:
                        del manifest[field]
                    else:
                        manifest[field] = value
                    self.manifest.write_text(json.dumps(manifest))
                    result = self.stage()
                    self.assertNotEqual(result.returncode, 0)
                    self.assertIn(field, result.stderr)
                    self.assertFalse(self.output.exists())

    def test_rejects_dummy_binary_with_matching_hashes(self):
        self.replace_member("gilt")
        result = self.stage()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("gilt", result.stderr)
        self.assertFalse(self.output.exists())

    def test_rejects_replaced_runtime_with_matching_hashes(self):
        archive = self.archive.read_bytes()
        manifest = self.manifest.read_bytes()
        for name in ("bootstrap/http.c", "bootstrap/json.js"):
            with self.subTest(name=name):
                self.archive.write_bytes(archive)
                self.manifest.write_bytes(manifest)
                self.replace_member(name)
                result = self.stage()
                self.assertNotEqual(result.returncode, 0)
                self.assertIn(f"{name}: packaged source mismatch", result.stderr)
                self.assertFalse(self.output.exists())

    def test_rebuild_compares_packaged_digest(self):
        result = self.stage()
        self.assertEqual(result.returncode, 0, result.stderr)
        result = self.stage("--rebuild")
        self.assertEqual(result.returncode, 0, result.stderr)
        expected = json.loads(self.manifest.read_bytes())["entries"]["gilt"]["sha256"]
        self.assertIn(expected, result.stdout)
        source = self.repo / "src/main.rs"
        source.write_text(source.read_text().replace("2027.2.3", "2027.2.4"))
        self.run_in_repo("git", "-c", "user.name=Test", "-c", "user.email=test@example.org",
                         "commit", "-am", "change compiler")
        manifest = json.loads(self.manifest.read_bytes())
        manifest["revision"] = self.run_in_repo("git", "rev-parse", "HEAD").stdout.strip()
        self.manifest.write_text(json.dumps(manifest))
        shutil.rmtree(self.output)
        result = self.stage()
        self.assertEqual(result.returncode, 0, result.stderr)
        result = self.stage("--rebuild")
        self.assertNotEqual(result.returncode, 0)
        self.assertIn(expected, result.stderr)

    def test_rebuild_with_registry_path_in_binary(self):
        home = Path(os.environ.get("CARGO_HOME", Path.home() / ".cargo"))
        if not list(home.glob("registry/cache/*/byteorder-1.5.0.crate")):
            self.skipTest("requires cached byteorder 1.5.0")
        self.env["CARGO_HOME"] = str(home)
        with (self.repo / "Cargo.toml").open("a") as cargo:
            cargo.write('[dependencies]\nbyteorder={version="=1.5.0",default-features=false}\n')
        source = self.repo / "src/main.rs"
        source.write_text(source.read_text().replace(
            "_: &core::panic::PanicInfo) -> ! {", "info: &core::panic::PanicInfo) -> ! { "
            "core::hint::black_box(info.location());").replace(
            "    unsafe", "    use byteorder::{ByteOrder, LittleEndian};\n"
            "    LittleEndian::read_u32(core::hint::black_box(&[0; 4]));\n    unsafe")
            + '#[unsafe(no_mangle)] pub extern "C" fn rust_eh_personality() {}\n')
        shutil.rmtree(self.archive.parent)
        self.package()
        with tarfile.open(self.archive) as tar:
            binary = tar.extractfile(f"gilt-2027.2.3-{HOST}/gilt").read()
            self.assertTrue(b"/cargo/registry/" in binary and b"/byteorder-1.5.0/" in binary)
        result = self.stage()
        self.assertEqual(result.returncode, 0, result.stderr)
        self.env["CARGO_HOME"] = str(self.repo.parent / "empty")
        result = self.stage("--rebuild")
        self.assertEqual(result.returncode, 0, result.stderr)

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
