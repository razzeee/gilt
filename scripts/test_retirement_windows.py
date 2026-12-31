import hashlib
import os
import struct
import subprocess
import sys
import unittest

from scripts import retirement_windows as windows


class WindowsChecks(unittest.TestCase):
    def test_cross_build_and_import_library_leave_native_checks_open(self):
        record = dict(schema="gilt-platform-v1", target="windows-x86_64", revision="a" * 40,
                      builder="linux-x86_64", host="windows-x86_64", execution="not-run",
                      rust_free=True, checks={"import-library": {"sha256": "b" * 64,
                                                                 "status": "passed"}})
        errors = windows.validate_windows(
            [record], "a" * 40, {"windows-x86_64": {"import-library": "b" * 64}}
        )
        for missing in ("windows-arm64", "builder", "execution", "/dll", "/client", "/echo"):
            self.assertIn(missing, "\n".join(errors))

    def test_build_must_match_reviewed_input_and_calling_convention(self):
        image = b"changed bytes"
        artifact = dict(path="program.exe", target="windows-arm64", backend="direct",
                        abi="aarch64-windows", execution="not-run",
                        sha256=hashlib.sha256(image).hexdigest())
        report = dict(source_proof={"status": "passed"}, artifacts=[artifact],
                      source_sha256="a" * 64, baseline_sha256="b" * 64)
        args = ("windows-arm64", "echo", {"program.exe": image}, "a" * 64, "b" * 64)
        for field, value in (("abi", "x86_64-windows"), ("sha256", "0" * 64),
                             ("backend", "llvm"), ("target", "windows-x86_64")):
            with self.subTest(field=field), self.assertRaisesRegex(ValueError, "program.exe"):
                windows.check_build(dict(report, artifacts=[dict(artifact, **{field: value})]), *args)
        with self.assertRaisesRegex(ValueError, "baseline"):
            windows.check_build(dict(report, baseline_sha256="c" * 64), *args)

    def test_import_library_must_link_both_calls_to_program_dll(self):
        exports = b" 1 0 00001000 gilt_abi_version\n 2 1 00001020 gilt_v1_flag\n"
        imports = b"    program.dll\n    0 gilt_abi_version\n    1 gilt_v1_flag\n  Summary\n  1000 .text\n"
        windows.check_link(exports, imports)
        for bad in (b"", imports.replace(b"program.dll", b"other.dll"),
                    imports.replace(b"    1", b"    other.dll\n    1")):
            with self.assertRaisesRegex(ValueError, "imports"):
                windows.check_link(exports, bad)
        for bad in (exports.replace(b"flag", b"renamed"),
                    exports + b" 3 2 00001040 unexpected\n"):
            with self.assertRaisesRegex(ValueError, "exports"):
                windows.check_link(bad, imports)

    def test_wrong_result_and_accepted_overflow_fail_separately(self):
        for data, output, status in (
            (b"0 255", "212", 0),
            (b"0 256", "", 0),
        ):
            with self.subTest(data=data), self.assertRaisesRegex(ValueError, repr(data)):
                windows.check_result("fixed", data, subprocess.CompletedProcess(
                    "program.exe", status, (output + "\r\n").encode() if output else b"", b""
                ))

    def test_each_architecture_requires_the_fixed_console_program(self):
        for target in ("windows-arm64", "windows-x86_64"):
            self.assertIn("fixed", windows.REQUIREMENTS[target])

    def test_x64_process_on_arm_is_not_native_for_either_target(self):
        for target in ("windows-arm64", "windows-x86_64"):
            with self.assertRaisesRegex(ValueError, "emulation"):
                windows.require_native(target, 0x8664, 0xAA64)
        with self.assertRaises(ValueError):
            windows.require_native("windows-x86_64", 0, 0xAA64)

    def test_reject_foreign_machine_and_dll_as_console(self):
        image = bytearray(512)
        image[:2] = b"MZ"
        struct.pack_into("<I", image, 60, 128)
        struct.pack_into("<4sH", image, 128, b"PE\0\0", 0x8664)
        struct.pack_into("<HHH", image, 148, 240, 0x22, 0x20B)
        struct.pack_into("<H", image, 220, 3)
        windows.check_pe(image, "windows-x86_64")
        with self.assertRaisesRegex(ValueError, "windows-arm64"):
            windows.check_pe(image, "windows-arm64")
        image[151] |= 0x20
        with self.assertRaisesRegex(ValueError, "console"):
            windows.check_pe(image, "windows-x86_64")

    def test_cross_build_cannot_supply_native_results(self):
        for target in ("windows-arm64", "windows-x86_64"):
            result = subprocess.run(
                [sys.executable, "-m", "scripts.retirement_windows", target,
                 "absent-stage/gilt-driver.exe", "a" * 64],
                capture_output=True, text=True,
            )
            self.assertNotEqual(result.returncode, 0)
            self.assertIn("error:", result.stderr)
            if os.name != "nt":
                self.assertIn("requires native Windows", result.stderr)
            self.assertEqual(result.stdout, "")
