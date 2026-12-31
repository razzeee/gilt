import hashlib
import io
import json
import os
from pathlib import Path
import subprocess
import sys
import tarfile
import tempfile
import unittest

import package_trial


ROOT = Path(__file__).resolve().parents[1]
PACKAGE = [sys.executable, ROOT / "scripts/package_trial.py"]


class TrialInventory(unittest.TestCase):
    def test_supported_minimum_is_independent_of_binary_requirements(self):
        data = json.loads((ROOT / "bootstrap/capabilities.json").read_bytes())
        requirements = [{"glibc_min": v, "libraries": ["libc.so.6"]} for v in ("2.38", "2.9", "2.36")]
        fields = package_trial.runtime_fields(data, requirements)
        self.assertEqual(fields["runtime"]["glibc_min"], "2.44")
        self.assertEqual(fields["runtime"]["glibc_required"], "2.38")
        self.assertEqual(fields["capabilities"], data)
        self.assertIn("glibc 2.44", data["host"])

    def test_newer_helper_blocks_the_package(self):
        data = json.loads((ROOT / "bootstrap/capabilities.json").read_bytes())
        requirements = [{"glibc_min": v, "libraries": ["libc.so.6"]} for v in ("2.44", "2.45")]
        with self.assertRaisesRegex(ValueError, "2.45.*2.44"):
            package_trial.runtime_fields(data, requirements)

    def test_only_the_independent_build_can_supply_package_members(self):
        with tempfile.TemporaryDirectory() as directory:
            work = Path(directory)
            archive = work / "trial.tar.gz"
            original = b"C built"
            entries = {"gilt": dict(type="file", mode=0o755, size=len(original),
                                    sha256=hashlib.sha256(original).hexdigest())}
            for name in ("stage/gilt", ".reference", "extra", "gilt"):
                with self.subTest(name=name):
                    with tarfile.open(archive, "w:gz") as package:
                        member = tarfile.TarInfo(f"trial/{name}")
                        member.mode = 0o755
                        member.size = len(original)
                        package.addfile(member, io.BytesIO(b"changed"))
                    with self.assertRaisesRegex(SystemExit, "unexpected entry|sha256 mismatch"):
                        package_trial.verify(archive, {"entries": entries})

    def test_build_paths_in_support_files_block_packaging(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory) / "trial"
            root.mkdir()
            (root / "baseline").write_bytes(b"debug=/home/builder/checkout")
            with self.assertRaisesRegex(SystemExit, "baseline: machine path"):
                package_trial.check_paths(root / "baseline")
            source = b'print("-x ir - -o /proc/self/fd/1");'
            binary = (b"-x ir - -o /proc" + bytes.fromhex("660f6f05e8ffffff488dbc24503500004889de48b8")
                      + b"/self/fd" + bytes.fromhex("488984246035000066c7842468350000")
                      + b"/1" + bytes.fromhex("c684246a350000000f29842450350000"))
            for name, data in (("driver.gilt", source), ("driver", binary)):
                path = root / name
                path.write_bytes(data)
                package_trial.check_paths(path)
                for bad in (data.replace(b"/1", b"/2"), data.replace(b"/proc", b"/user"),
                            data.replace(b"/1", b"/10"), data + b"\0/self/fd"):
                    path.write_bytes(bad)
                    with self.assertRaisesRegex(SystemExit, "machine path"):
                        package_trial.check_paths(path)
                (root / "baseline").write_bytes(data)
                with self.assertRaisesRegex(SystemExit, "machine path"):
                    package_trial.check_paths(root / "baseline")


@unittest.skipUnless(os.environ.get("GILT_TEST_PACKAGE"), "requires two C builds")
class TrialPackage(unittest.TestCase):
    def test_relocated_trial(self):
        with tempfile.TemporaryDirectory() as directory:
            work = Path(directory)
            output = work / "private"
            subprocess.run([*PACKAGE, "write", output], cwd=work, check=True)
            archive, = output.glob("*.tar.gz")
            manifest = json.loads(Path(f"{archive}.json").read_bytes())
            version = (ROOT / "VERSION").read_text().strip()
            self.assertEqual(manifest["version"], version)
            self.assertEqual(output.stat().st_mode & 0o777, 0o700)
            with tarfile.open(archive) as package:
                package.extractall(work, filter="data")
            trial = (work / archive.name.removesuffix(".tar.gz")).rename(work / "moved trial")
            independent = work / "launcher"
            subprocess.run(["gcc", "-std=c11", "-O2", "-s", ROOT / "bootstrap/driver.c",
                            "-o", independent], check=True)
            self.assertEqual(independent.read_bytes(), (trial / "gilt").read_bytes())
            executables = [p for p in trial.iterdir() if p.is_file() and os.access(p, os.X_OK)]
            symbols = subprocess.check_output(["readelf", "-V", *executables], text=True)
            versions = [line.split("GLIBC_")[1].split()[0] for line in symbols.splitlines()
                        if "Name: GLIBC_" in line and "Flags: none" in line]
            floor = max(versions, key=lambda v: list(map(int, v.split("."))))
            self.assertEqual(manifest["runtime"]["glibc_min"], "2.44")
            self.assertEqual(manifest["runtime"]["glibc_required"], floor)
            data = json.loads((ROOT / "bootstrap/capabilities.json").read_bytes())
            self.assertEqual(manifest["capabilities"], data)
            self.assertFalse((trial / "stage").exists())
            trap = work / "gilt"
            trap.write_text("#!/bin/sh\n: > called\nexit 99\n")
            trap.chmod(0o755)

            def run(*args, status=0):
                result = subprocess.run([trial / "gilt", *args], cwd=work,
                                        env={"PATH": directory, "TMPDIR": directory},
                                        capture_output=True, text=True)
                self.assertFalse((work / "called").exists())
                self.assertEqual(result.returncode, status, result)
                return result.stdout

            self.assertEqual(run("--version"), f"gilt {version}\n")
            self.assertEqual(run("-V"), f"gilt {version}\n")
            self.assertIn("samples", run("--help"))
            self.assertEqual(run("skills"), (ROOT / "skills/gilt-standalone/SKILL.md").read_text())
            run("samples", trial / "examples/transfer.gilt")
            report = json.loads(run("check", trial / "examples/transfer.gilt", "--edition", "1", "--json"))
            self.assertEqual(report["schema_version"], 2)
            run("lint", status=2)
            node = subprocess.check_output(["node", "-p", "process.execPath"], text=True).strip()
            (work / "node").symlink_to(node)
            run("init", "counter", "--app", "counter")
            project = json.loads(run("check", "counter", "--json"))
            self.assertEqual(project["schema_version"], 2)
            self.assertEqual(project["status"], "passed")
            frames = run("replay", "counter", "increment", "increment").splitlines()
            self.assertEqual([json.loads(frame)["state"] for frame in frames], [0, 1, 2])
            subprocess.run([*PACKAGE, "check", output], cwd=work, check=True)
            for key in ("runtime", "capabilities", "entries", "version", "revision"):
                with self.subTest(key=key):
                    Path(f"{archive}.json").write_bytes(package_trial.encode(manifest | {key: None}))
                    with self.assertRaisesRegex(ValueError, "manifest differs"):
                        package_trial.verify(archive, manifest)
