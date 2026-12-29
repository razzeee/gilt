from pathlib import Path
from subprocess import CompletedProcess
import tempfile
import unittest
from unittest.mock import patch

from check_linux_offline import BUILDS, check


def before_build(*, first=True):
    startup = [
        CompletedProcess([], 0, "gilt 0.1.0", ""),
        CompletedProcess([], 0, "gilt prove\ngilt build", ""),
        CompletedProcess([], 0, "name: gilt\nensures", ""),
    ] if first else []
    return startup + [
        CompletedProcess([], 0, "1 tests passed\nExamples only", ""),
        CompletedProcess([], 0, "identity: verified\nZ3 version", ""),
        CompletedProcess([], 1, "", 'error[postcondition] counterexample: {"x":255}'),
    ]


class OfflineCheck(unittest.TestCase):
    def check_without_ld(self, reason, *, leave_output=False):
        error = (f"gilt: native clang: error: unable to execute command: {reason}\n"
                 "clang: error: linker command failed with exit code 1")
        failure = CompletedProcess([], 2, "", error)
        responses = iter(before_build() + [failure] + before_build(first=False) + [failure])

        def run(args, **kwargs):
            if leave_output and args[1] == "build":
                (kwargs["cwd"] / args[args.index("--out") + 1]).mkdir()
            return next(responses)

        with tempfile.TemporaryDirectory() as temp, \
                patch.dict(BUILDS, {"llvm": BUILDS["llvm"]}, clear=True), \
                patch("shutil.which", return_value="/usr/bin/true"), \
                patch("subprocess.run", side_effect=run):
            work = Path(temp)
            root = work / "gilt-0.1.0-x86_64-unknown-linux-gnu"
            return check(root, work, "ld")

    def test_clang_missing_linker(self):
        for reason in ('Executable "ld" doesn\'t exist!',
                       "posix_spawn failed: No such file or directory"):
            with self.subTest(reason=reason):
                self.assertEqual(self.check_without_ld(reason), "without ld")

    def test_clang_unrelated_execution_error(self):
        for reason in ('Executable "as" doesn\'t exist!', "Permission denied"):
            with self.subTest(reason=reason), self.assertRaisesRegex(SystemExit, reason):
                self.check_without_ld(reason)

    def test_clang_missing_linker_must_leave_no_output(self):
        with self.assertRaisesRegex(SystemExit, "Failed build left without ld/llvm-gilt"):
            self.check_without_ld('Executable "ld" doesn\'t exist!', leave_output=True)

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
                responses = before_build()
                responses.append(CompletedProcess([], 2, "", error))
                with patch("shutil.which", return_value="/usr/bin/true"), \
                        patch("subprocess.run", side_effect=responses):
                    with self.assertRaisesRegex(SystemExit, error):
                        check(root, work, tool)
