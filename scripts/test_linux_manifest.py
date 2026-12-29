from pathlib import Path
import shutil
import tempfile
import unittest

from linux_manifest import PACKAGE_FILES, inventory


class LinuxManifest(unittest.TestCase):
    def test_bootstrap_sources_are_portable(self):
        repo = Path(__file__).resolve().parents[1]
        with tempfile.TemporaryDirectory() as work:
            root = Path(work) / "package"
            (root / "bootstrap").mkdir(parents=True)
            for name in PACKAGE_FILES:
                if name.startswith("bootstrap/"):
                    source = repo / name
                    if not source.exists():
                        source = repo / "src" / source.name
                    shutil.copyfile(source, root / name)
                else:
                    (root / name).touch()
            inventory(root, writing=True)
            with (root / "bootstrap/driver.c").open("a") as driver:
                driver.write('"/opt/tools/sha256sum"\n')
            with self.assertRaisesRegex(SystemExit, "bootstrap/driver.c: machine path"):
                inventory(root, writing=True)
