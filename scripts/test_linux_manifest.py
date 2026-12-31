from contextlib import chdir
import os
from pathlib import Path
import shutil
import subprocess
import tarfile
import tempfile
import unittest
from unittest.mock import patch

from linux_manifest import PACKAGE_FILES, PACKAGE_SOURCES, cargo_features, check_archive, inventory


class LinuxManifest(unittest.TestCase):
    def test_machine_path_diagnostics_hide_binary_contents(self):
        cases = (
            (b"secret/home/private", "prefix", 6, "other"),
            (b"\x00/private-cache", "configured", 1, "other"),
            (b"\x00-I/opt/secret", "absolute", 3, "other"),
            (b"\x49\xb9/usr/libH/secret", "absolute", 2, "movabs"),
        )
        with tempfile.TemporaryDirectory() as work, patch.dict(os.environ, CARGO_HOME="/private-cache"):
            root = Path(work)
            for content, category, offset, instruction in cases:
                for writing in (True, False):
                    with self.subTest(category=category, writing=writing):
                        (root / "gilt").write_bytes(content + b"\x1b\n" + b"secret" * 100)
                        with self.assertRaises(SystemExit) as error:
                            inventory(root, writing)
                        self.assertRegex(str(error.exception), (
                            rf"\Agilt: machine path in package \({category}, offset {offset}, "
                            rf"{instruction}, [x0#/]*\|/[x0#/]{{1,31}}\)\Z"
                        ))

    def test_packed_runtime_strings_in_compiler(self):
        layouts = (
            (b"/usr/lib/libSystem.B.dylib",
             b"fatal runtime error: thread local panicked on drop, aborting\n"),
            (b"/dev/random",
             b"failed to generate random datathe number of hardware threads is not known "
             b"for the target platform/usr/lib/debug/.build-id//usr/lib/debugfatal runtime error: "
             b"the System allocator may not use TLS with destructors, aborting\n"),
        )
        with tempfile.TemporaryDirectory() as work:
            root = Path(work) / "package"
            (root / "bootstrap").mkdir(parents=True)
            for name in PACKAGE_FILES:
                (root / name).touch()
            for path, suffix in layouts:
                for writing in (True, False):
                    with self.subTest(path=path, writing=writing):
                        (root / "gilt").write_bytes(path + suffix)
                        inventory(root, writing)
                        (root / "gilt").write_bytes(b"")
                        (root / "unions.gilt").write_bytes(path + suffix)
                        with self.assertRaisesRegex(SystemExit, "unions.gilt: machine path"):
                            inventory(root, writing)
                        (root / "unions.gilt").write_bytes(b"")
                        for tail in (b"/builder", suffix[:6] + b"/builder", suffix[:-1] + b"/builder"):
                            (root / "gilt").write_bytes(path + tail)
                            with self.assertRaisesRegex(SystemExit, "gilt: machine path"):
                                inventory(root, writing)

    def test_apple_install_name_requires_driver_print_argument(self):
        with tempfile.TemporaryDirectory() as work:
            root = Path(work) / "package"
            (root / "bootstrap").mkdir(parents=True)
            for name in PACKAGE_FILES:
                (root / name).touch()
            driver = "bootstrap/driver.gilt"
            statement = 'print("install-name: /usr/lib/libSystem.B.dylib");'
            for writing in (True, False):
                for name, text in (
                    (driver, 'print("/usr/lib/libSystem.B.dylib");'),
                    (driver, 'print("install-name: /opt/local/libSystem.B.dylib");'),
                    (driver, 'print("install-name: /usr/lib/libSystem.B.dylib/secret");'),
                    (driver, 'write("install-name: /usr/lib/libSystem.B.dylib");'),
                    (driver, "// " + statement),
                    ("bootstrap/driver.c", statement),
                    ("unions.gilt", statement),
                ):
                    with self.subTest(name=name, text=text, writing=writing):
                        (root / name).write_text(text + "\n")
                        with self.assertRaisesRegex(SystemExit, f"{name}: machine path"):
                            inventory(root, writing)
                        (root / name).write_bytes(b"")
                (root / driver).write_text(statement + "\n")
                inventory(root, writing)
                (root / driver).write_bytes(b"")

    def test_recomputed_manifest_cannot_replace_license(self):
        with tempfile.TemporaryDirectory() as work:
            root = Path(work) / "package"
            (root / "bootstrap").mkdir(parents=True)
            for name in PACKAGE_FILES:
                (root / name).touch()
            (root / "LICENSE").write_text("wrong terms")
            archive = Path(work) / "package.tar.gz"
            entries = inventory(root, writing=True)
            with tarfile.open(archive, "w:gz") as package:
                for name in entries:
                    package.add(root / name, arcname=f"package/{name}", recursive=False)
            with self.assertRaisesRegex(SystemExit, "LICENSE"):
                check_archive(archive, root, entries)

    def test_resolved_default_features(self):
        with tempfile.TemporaryDirectory() as work:
            root = Path(work)
            (root / "src").mkdir()
            (root / "src/main.rs").touch()
            (root / "Cargo.toml").write_text(
                '[package]\nname="gilt"\nversion="1.2.3"\n'
                '[features]\ndefault=["editor"]\neditor=["syntax"]\nsyntax=[]\nunused=[]\n'
            )
            subprocess.run(["cargo", "generate-lockfile", "--offline"], cwd=root, check=True)
            with chdir(root):
                self.assertEqual(cargo_features("x86_64-unknown-linux-gnu"),
                                 ["default", "editor", "syntax"])

    def test_bootstrap_sources_are_portable(self):
        repo = Path(__file__).resolve().parents[1]
        with tempfile.TemporaryDirectory() as work:
            root = Path(work) / "package"
            (root / "bootstrap").mkdir(parents=True)
            for name in PACKAGE_FILES:
                if name in PACKAGE_SOURCES:
                    shutil.copyfile(repo / PACKAGE_SOURCES[name], root / name)
                else:
                    (root / name).touch()
            for writing in (True, False):
                inventory(root, writing)
                for name, argument in (
                    ("bootstrap/driver.gilt", "-x ir - -o /proc/self/fd/10"),
                    ("bootstrap/driver.gilt", "-x ir - -o /proc/self/fd/1/private"),
                    ("bootstrap/driver.gilt", "/proc/self/fd/1"),
                    ("bootstrap/driver.c", "-x ir - -o /proc/self/fd/1"),
                ):
                    with self.subTest(name=name, argument=argument, writing=writing):
                        with (root / name).open("a") as driver:
                            driver.write(f'print("{argument}");\n')
                        with self.assertRaisesRegex(SystemExit, f"{name}: machine path"):
                            inventory(root, writing)
                        shutil.copyfile(repo / PACKAGE_SOURCES[name], root / name)
            with (root / "bootstrap/driver.c").open("a") as driver:
                driver.write('"/opt/tools/sha256sum"\n')
            with self.assertRaisesRegex(SystemExit, "bootstrap/driver.c: machine path"):
                inventory(root, writing=True)
