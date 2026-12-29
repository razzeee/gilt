from pathlib import Path
from subprocess import CompletedProcess
import tempfile
import unittest
from unittest.mock import patch

from check_linux_offline import check


class OfflineCheck(unittest.TestCase):
    def test_build_error_must_name_operation_and_missing_prerequisite(self):
        for tool, error in [
            ("as", "gilt: native cannot write without as/c-gilt"),
            ("ld", "gilt: native cannot write without ld/c-gilt"),
            ("gcc", "targets: native\ngilt: missing gcc"),
            ("libc development files", "gilt: native subprocess failed: unrelated error"),
        ]:
            with self.subTest(tool=tool), tempfile.TemporaryDirectory() as temp:
                work = Path(temp)
                root = work / "gilt-0.1.0-x86_64-unknown-linux-gnu"
                responses = [
                    CompletedProcess([], 0, text, "") for text in (
                        "gilt 0.1.0", "gilt prove\ngilt build", "name: gilt\nensures",
                        "1 tests passed\nExamples only", "identity: verified\nZ3 version",
                    )
                ]
                responses.append(CompletedProcess(
                    [], 1, "", 'error[postcondition] counterexample: {"x":255}'
                ))
                responses.append(CompletedProcess([], 2, "", error))
                with patch("shutil.which", return_value="/usr/bin/true"), \
                        patch("subprocess.run", side_effect=responses):
                    with self.assertRaisesRegex(SystemExit, error):
                        check(root, work, tool)
