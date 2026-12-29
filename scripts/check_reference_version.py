import os
from pathlib import Path
import subprocess
import tempfile
import unittest

from compiler_version import reference_version


ROOT = Path(__file__).resolve().parents[1]


class ReferenceVersion(unittest.TestCase):
    def test_build_date_does_not_change_cli_version(self):
        committed = subprocess.check_output(["git", "show", "HEAD:VERSION"], cwd=ROOT)
        version = committed.removesuffix(b"\n")
        self.assertEqual(reference_version(ROOT).encode(), version)
        expected = b"gilt " + version + b"\n"
        for epoch in ("1796083200", "1798761600"):
            with self.subTest(epoch=epoch), tempfile.TemporaryDirectory() as work:
                target = Path(work) / "target"
                env = dict(os.environ, SOURCE_DATE_EPOCH=epoch, CARGO_BUILD_BUILD_DIR=str(target))
                subprocess.run(["cargo", "build", "--locked", "--bin", "gilt", "--target-dir", target],
                               cwd=ROOT, env=env, check=True)
                output = subprocess.check_output([target / "debug/gilt", "--version"], cwd=work)
                self.assertEqual(output, expected)


if __name__ == "__main__":
    unittest.main()
