import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest
from unittest.mock import patch

import check_support


class Support(unittest.TestCase):
    def test_installed_all_reports_targets_only_production_selects(self):
        executables = ["linux-arm64", "macos-arm64", "macos-x86_64", "windows-arm64", "windows-x86_64"]
        with patch.object(check_support, "run", return_value=subprocess.CompletedProcess([], 2, "", "")):
            for group, missing in (("all", executables), ("all --emit exe", executables),
                                   ("all --emit module", []), ("all --emit staticlib", []),
                                   ("all --emit object", ["linux-arm64"]),
                                   ("all --emit sharedlib", ["linux-arm64", "macos-arm64", "windows-x86_64"])):
                row, = check_support.publish("installed", "gilt", group)
                self.assertEqual(row["missing_production_targets"], missing)

    def test_cross_library_requires_every_artifact_and_digest(self):
        def publish(root, *args):
            out = root / "release"
            out.mkdir()
            artifacts = []
            for name in paths:
                if name == bad and fault == "omitted":
                    continue
                data = name.encode()
                if name != bad or fault != "missing":
                    (out / name).write_bytes(b"" if name == bad and fault == "empty" else data)
                if name == bad and fault == "digest":
                    data += b"!"
                artifacts.append(dict(target=target, backend="llvm", abi=abi, path=name,
                                      sha256=hashlib.sha256(data).hexdigest(),
                                      translation_validation="not-run", execution="not-run",
                                      certificate_replay="not-run"))
            (out / "build.json").write_text(json.dumps(dict(source_proof=dict(status="passed"),
                certificate_replay="not-run", executables_validated=False, artifacts=artifacts)))
            return subprocess.CompletedProcess(args, 0, "", "")

        with patch.object(check_support, "run", publish):
            for target, abi, paths in (
                    ("windows-x86_64", "x86_64-windows-gilt-v1", ("program.dll", "program.lib", "program.h")),
                    ("macos-arm64", "aarch64-apple-darwin-gilt-v1", ("libprogram.dylib", "program.h"))):
                for bad in paths:
                    for fault in ("", "omitted", "missing", "empty", "digest"):
                        with self.subTest(target=target, bad=bad, fault=fault):
                            row, = check_support.publish("installed", "gilt", target + " sharedlib llvm")
                            self.assertEqual(row["matches"], not fault, row)

    def test_installed_matrix_rejects_fallback_and_misclassified_diagnostics(self):
        module = "use --target web or --target wasm with --emit module and no native backend"
        errors = {
            "--target web --emit exe": ("emit", module),
            "--emit staticlib --backend llvm": ("backend", "--emit staticlib requires --backend direct"),
            "--target web --target wasm --backend c": ("backend", module),
            "--target native --require-translation-validation": (
                "proof", "translation validation requires one native direct executable"),
        }

        def run(root, tool, *args):
            if "--list-targets" in args:
                return subprocess.CompletedProcess(args, 0, "", "")
            flags = " ".join(args[2 if args[0] == "runtime" else 4:-2])
            if flags not in errors:
                return subprocess.CompletedProcess(args, 2, "", "gilt: cannot publish build to a new directory\n")
            code, message = errors[flags]
            return subprocess.CompletedProcess(args, 2, "", template.format(code=code, message=message))

        with (patch.object(check_support, "run", run),
              patch.object(check_support, "advertised", return_value={"web exe": "unsupported"}),
              patch.object(check_support, "source_cases", return_value=[]),
              patch.object(check_support, "publish", return_value=[]),
              patch.object(check_support, "driver_replay", return_value=[])):
            for template, expected in (("gilt: invalid [unsupported-{code}]: {message}\n", True),
                                       ("gilt: invalid [unsupported-option]: {message}\n", False),
                                       ("gilt: {message}\n", False)):
                rows = [row for row in check_support.matrix("installed", "gilt")
                        if row["command"].endswith("--out candidate")]
                self.assertEqual([row["matches"] for row in rows], [expected] * len(errors))

    @unittest.skipUnless(os.getenv("GILT_PRODUCTION"), "requires a production compiler")
    def test_tagged_identity_rejects_a_weaker_payload_guarantee(self):
        tool = Path(os.environ["GILT_PRODUCTION"]).resolve()
        with tempfile.TemporaryDirectory() as work:
            root = Path(work)
            def prove():
                check_support.inputs(root, "Option<u8>")
                return check_support.run(root, tool, "prove", "probe.gilt", "--baseline", "base.json")

            prove().check_returncode()
            trusted = (root / "base.json").read_bytes()
            weaker = check_support.TAGGED_IDENTITY.replace("n == v", "true")
            with patch.object(check_support, "TAGGED_IDENTITY", weaker):
                result = prove()
            self.assertEqual((root / "base.json").read_bytes(), trusted)
            self.assertEqual(result.returncode, 1, result)
            self.assertIn("contract-changed", result.stdout)

    def test_bad_web_abi_does_not_hide_the_wasm_result(self):
        def publish(root, *args):
            out = root / "release"
            out.mkdir()
            artifacts = []
            for target, backend, abi, path in (("web", "javascript", "wrong", "program.mjs"),
                                               ("wasm", "wasm", "wasm", "program.wasm")):
                (out / path).write_bytes(b"artifact")
                artifacts.append(dict(target=target, backend=backend, abi=abi, path=path,
                                      certificate_replay="not-run", execution="not-run",
                                      translation_validation="not-run"))
            (out / "build.json").write_text(json.dumps(dict(source_proof=dict(status="passed"),
                certificate_replay="not-run", executables_validated=False, artifacts=artifacts)))
            return subprocess.CompletedProcess(args, 0, "", "")

        with patch.object(check_support, "run", publish), patch.object(check_support, "execute", return_value="passed"):
            rows = list(check_support.publish("production", "gilt", "all --emit module"))
        self.assertEqual([(r["target"], r["abi"], r["path"], r["matches"]) for r in rows],
                         [("web", "es-module", "program.mjs", False), ("wasm", "wasm", "program.wasm", True)])

    @unittest.skipUnless(shutil.which("node"), "requires Node")
    def test_installed_web_checks_the_carrier_and_reports_a_wrong_endpoint(self):
        with tempfile.TemporaryDirectory() as work:
            path = Path(work, "program.mjs")
            for expression, message in (("x", "Missing expected exception"),
                                        ("x === 255 ? 0 : x", "255")):
                path.write_text(f"export function identity(x) {{return {expression}}}")
                with self.assertRaisesRegex(ValueError, message):
                    check_support.execute(work, "web module javascript", False, "u8", "installed")

    def test_driver_modules_require_the_published_abis(self):
        for route, abi in (("web module javascript", "gilt-js-v2"), ("wasm module c", "gilt-wasm-v1")):
            self.assertEqual(check_support.artifact_identity("installed", route, False, False)["abi"], abi)

    def test_unknown_replay_option_cannot_count_as_a_replay_rejection(self):
        unknown = subprocess.CompletedProcess([], 2, "", "gilt: unknown build option --require-replay")
        generated = subprocess.CompletedProcess([], 0, "", "")
        with patch.object(check_support, "run", side_effect=[generated, unknown, unknown]):
            rows = list(check_support.driver_replay("gilt-driver", __file__))
        self.assertEqual([(r["type"], r["matches"]) for r in rows], [("bool", False), ("u8", False)])
        reason = "unsupported function: expected call-free Boolean expressions within replay limits\n"
        for prefix, expected in (("invalid [unsupported-proof]: ", True), ("", False)):
            integer = subprocess.CompletedProcess([], 1, "", "gilt obligation: " + prefix + reason)
            with patch.object(check_support, "run", side_effect=[generated, unknown, integer]):
                _, row = check_support.driver_replay("gilt-driver", __file__)
            self.assertEqual(row["matches"], expected)

    def test_native_library_and_object_require_the_matching_header(self):
        for compiler, route, path in (("production", "native sharedlib llvm", "libprogram.so"),
                                      ("installed", "linux-arm64 object direct", "program.o"),
                                      ("installed", "linux-arm64 sharedlib direct", "libprogram.so"),
                                      ("installed", "native sharedlib direct", "libprogram.so"),
                                      ("installed", "native staticlib direct", "libprogram.a"),
                                      ("installed", "native object direct", "program.o")):
            target, _, backend = route.split()
            abi = "aarch64-linux-aapcs64-gilt-v1" if target == "linux-arm64" else "x86_64-linux-sysv-gilt-v1"
            artifact = dict(target=target, backend=backend, abi=abi,
                            path=path, execution="not-run", translation_validation="not-run",
                            certificate_replay="not-run")
            report = dict(source_proof={"status": "passed"}, executables_validated=False,
                          certificate_replay="not-run", artifacts=[artifact])
            with self.assertRaisesRegex(ValueError, "program.h"):
                check_support.evidence(compiler, route, report)
            report["artifacts"].append(dict(artifact, path="program.h"))
            check_support.evidence(compiler, route, report)
            artifact["abi"] = "x86_64-linux-sysv-gilt-v2"
            with self.assertRaisesRegex(ValueError, "abi"):
                check_support.evidence(compiler, route, report)

    def test_static_client_rejects_bad_export_and_wrong_answer(self):
        with tempfile.TemporaryDirectory() as work:
            root = Path(work)
            (root / "program.h").write_text(
                "#include <stdint.h>\nint32_t gilt_v1_identity(uint8_t, uint8_t *);\n")
            for name, result, failure in (("other", "x", "gilt_v1_identity"),
                                          ("identity", "x == 127 ? 0 : x", "expected 127, got 0")):
                body = (f"#include <stdint.h>\nint32_t gilt_v1_{name}(uint8_t x, uint8_t *out) "
                        f"{{ *out = {result}; return 0; }}")
                subprocess.run(["gcc", "-x", "c", "-", "-c", "-o", "bad.o"],
                               input=body, cwd=root, text=True, check=True)
                subprocess.run(["ar", "rcs", "libprogram.a", "bad.o"], cwd=root, check=True)
                with self.assertRaisesRegex(ValueError, failure):
                    check_support.execute(root, "native staticlib direct", False, "u8", "installed")

    @unittest.skipUnless(os.getenv("GILT_SUPPORT_BUILDS"), "requires publication checks")
    def test_native_consumers_call_the_published_identity(self):
        tool = Path(os.environ["GILT_SUPPORT_BUILDS"]).resolve()
        for route, scalar, path in (("native sharedlib llvm", "Option<u8>", "libprogram.so"),
                                    ("native staticlib direct", "u8", "libprogram.a"),
                                    ("native object direct", "u8", "program.o")):
            with self.subTest(route=route):
                row, = check_support.publish("production", tool, route)
                self.assertTrue(row["matches"], row)
                self.assertEqual((row["type"], row["path"], row["abi"], row["execution"]),
                                 (scalar, path, "x86_64-linux-sysv-gilt-v1", "passed"))

    @unittest.skipUnless(os.getenv("GILT_SUPPORT_BUILDS"), "requires publication checks")
    def test_production_publications_cover_combined_targets_and_runtime_exports(self):
        tool = Path(os.environ["GILT_SUPPORT_BUILDS"]).resolve()
        rows = list(check_support.matrix("production", tool))
        wide = [r for r in rows if r["type"] == "u16" and r["matches"]]
        self.assertEqual({r["route"] for r in wide if r["execution"] == "passed"},
                         {"native exe c", "native sharedlib c", "web module javascript",
                          "native exe llvm", "native exe direct", "wasm module wasm"})
        self.assertEqual({tuple(r["target"]) for r in wide
                          if r["expected"] == "rejected" and r["unchanged"]},
                         {("native", "web"), ("native",)})
        self.assertTrue(any(r["translation_validation"] == "unsupported" for r in wide))
        for route, count in (("all", 8), ("all --emit exe", 6), ("all --emit module", 2),
                             ("all --emit object", 2), ("all --emit sharedlib", 4),
                             ("all --emit staticlib", 1)):
            command = f"build probe.gilt --baseline base.json --target {route} --out release"
            outputs = [r for r in rows if r["command"] == command and r["matches"]]
            self.assertEqual(len({r["target"] for r in outputs}), count, command)
        exports = {(r["abi"], r["execution"]) for r in rows
                   if r["command"].startswith("runtime probe.gilt --emit ") and r["matches"]}
        self.assertEqual(exports, {("gilt-js-v2", "passed"), ("gilt-wasm-v1", "passed"),
                                    ("x86_64-linux-sysv-gilt-v2", "passed")})

    def test_runtime_javascript_requires_the_number_byte_abi(self):
        artifact = dict(target="web", backend="javascript", abi="gilt-js-v2",
                        path="program.mjs", execution="not-run", translation_validation="not-run")
        report = dict(source_proof=None, executables_validated=False, artifacts=[artifact])
        check_support.evidence("production", "web module javascript", report, runtime=True)
        artifact["abi"] = "gilt-js-v1"
        with self.assertRaisesRegex(ValueError, "abi"):
            check_support.evidence("production", "web module javascript", report, runtime=True)

    def test_string_rejection_requires_the_content_comparison(self):
        for compiler, status, scalar, diagnostic in (
            ("installed", 2, "string", {"code": "unsupported-proof", "expression": "result == x",
                                        "message": "unsupported string content reasoning; use string lengths or bounds"}),
            ("production", 1, "string", {"code": "unsupported", "message":
                "symbolic verification supports string lengths and bounds, but not string content comparisons"}),
        ):
            error = dict(diagnostic, start=41, end=52)
            self.assertTrue(check_support.type_rejection(compiler, status, scalar, error))
            for change in (dict(code="io"), dict(message="missing file"), dict(start=15, end=21)):
                self.assertFalse(check_support.type_rejection(compiler, status, scalar, error | change))
        self.assertFalse(check_support.type_rejection("installed", 2, "f32", error))

    def test_standalone_string_content_requires_one_invalid_diagnostic(self):
        error = {"code": "unsupported-proof", "expression": "result == x", "start": 41, "end": 52,
                 "message": "unsupported string content reasoning; use string lengths or bounds"}
        for status, diagnostics, stderr, expected in (
            ("invalid", [error], "", True),
            ("failed", [error], "", False),
            ("passed", [error], "", False),
            ("invalid", [], "", False),
            ("invalid", [error | {"code": "unsupported-option"}], "", False),
            ("invalid", [error, error], "", False),
            ("invalid", [error], "unexpected diagnostic\n", False),
        ):
            with self.subTest(status=status, diagnostics=diagnostics, stderr=stderr):
                report = json.dumps({"status": status, "diagnostics": diagnostics})
                result = subprocess.CompletedProcess([], 2, report, stderr)
                with patch.object(check_support, "CHECKS", {}), patch.object(check_support, "run", return_value=result):
                    row, = (r for r in check_support.source_cases("installed", "gilt") if r["operation"] == "content")
                self.assertEqual(row["matches"], expected)

    @unittest.skipUnless(os.getenv("GILT_SUPPORT_BUILDS"), "requires publication checks")
    def test_wasm_rejection_discards_staged_web_module(self):
        tool = Path(os.environ["GILT_SUPPORT_BUILDS"]).resolve()
        row = check_support.rejected("production", tool, "--target web --target wasm",
                                     "wasm requires total functions", guarded=True)
        self.assertTrue(row["matches"], row)
        self.assertIn("targets: web,wasm", row["stderr"])
        self.assertTrue(row["unchanged"])

    def test_direct_translation_requires_all_byte_inputs(self):
        artifact = {"target": "native", "backend": "direct", "abi": "x86_64-linux",
                    "path": "program", "execution": "not-run", "certificate_replay": "not-run",
                    "translation_validation": "passed", "inputs_checked": 255}
        report = {"source_proof": {"status": "passed"}, "executables_validated": True,
                  "certificate_replay": "not-run", "artifacts": [artifact]}
        with self.assertRaisesRegex(ValueError, "inputs_checked"):
            check_support.evidence("production", "native exe direct", report)
        artifact["inputs_checked"] = 256
        row = check_support.evidence("production", "native exe direct", report)
        self.assertEqual(row["translation_validation"], "passed")
        self.assertEqual(row["execution"], "not-run")

    def test_build_matrix_exercises_every_listed_target_and_alias(self):
        routes = set(check_support.TARGETS)
        self.assertIn("native sharedlib llvm", routes)
        self.assertEqual({r for r in routes if r.startswith("all")}, set(check_support.ALL))
        for route in routes - check_support.ALL.keys():
            flags, resolved = check_support.build_flags(route)
            self.assertIn("--target " + route.split()[0], flags)
            self.assertIn(resolved, check_support.ABI.keys() | {"native exe c", "native exe llvm"})
        self.assertEqual(check_support.build_flags("wasm module c")[0],
                         "--target wasm --emit module")
        self.assertEqual(check_support.build_flags("linux-x86_64 alias native")[1], "native exe c")

    def test_failed_mixed_build_must_leave_the_release_tree_intact(self):
        with tempfile.TemporaryDirectory() as work:
            root = Path(work)
            old = root / "release"
            old.mkdir()
            module = old / "program.mjs"
            module.write_bytes(b"old")
            before = check_support.snapshot(root)
            module.write_bytes(b"new")
            self.assertNotEqual(before, check_support.snapshot(root))
            module.write_bytes(b"old")
            (root / ".staged").mkdir()
            self.assertNotEqual(before, check_support.snapshot(root))

    @unittest.skipUnless(os.getenv("GILT_PRODUCTION"), "requires a production compiler")
    def test_source_matrix_checks_boundaries_and_string_comparison(self):
        tool = Path(os.environ["GILT_PRODUCTION"]).resolve()
        rows = list(check_support.source_cases("production", tool))
        self.assertTrue(all(row["matches"] for row in rows), rows)
        proofs = [r for r in rows if r["command"] == "prove probe.gilt --json"]
        self.assertEqual({r["type"] for r in proofs if r["source_proof"] == "passed"},
                         {"bool", "u8", "u16", "u32", "u64", "i8", "i16", "i32", "i64", "f32", "f64", "string"})
        replay = {r["type"]: r["certificate_replay"] for r in rows if "--replay" in r["command"]}
        self.assertEqual(replay, {"bool": "passed", "u16": "failed"})
        self.assertEqual({r["type"] for r in proofs if r["expected"] == "unsupported"},
                         {"string"})

    def test_source_proof_does_not_establish_artifact_evidence(self):
        artifact = {"target": "web", "backend": "javascript", "abi": "es-module",
                    "path": "program.mjs", "execution": "not-run",
                    "translation_validation": "not-run", "certificate_replay": "not-run"}
        report = {"source_proof": {"status": "passed"}, "executables_validated": False,
                  "certificate_replay": "not-run", "artifacts": [artifact]}
        row = check_support.evidence("production", "web module javascript", report)
        self.assertEqual(row["source_proof"], "passed")
        for field in ("execution", "translation_validation", "certificate_replay"):
            self.assertEqual(row[field], "not-run")
            with self.assertRaisesRegex(ValueError, field):
                check_support.evidence("production", "web module javascript",
                                       dict(report, artifacts=[dict(artifact, **{field: "passed"})]))
        with self.assertRaisesRegex(ValueError, "abi"):
            check_support.evidence("production", "web module javascript",
                                   dict(report, artifacts=[dict(artifact, abi="gilt-js-v1")]))

    def test_installed_listing_requires_review_of_new_and_missing_routes(self):
        listing = """verification available z3
translation validation native exe direct linux-x86-64-u8-v1
JSON baseline available
native exe c available gcc
native exe direct available x86_64-linux
native object direct available x86_64-linux-sysv-gilt-v1
native staticlib direct available x86_64-linux-sysv-gilt-v1
native sharedlib direct available ld
native sharedlib c available gcc
native exe llvm available clang, available ld.bfd
native sharedlib llvm available clang, available ld.bfd
macos-arm64 exe direct available clang, available ld64.lld
macos-x86_64 exe direct available clang, available ld64.lld
macos-arm64 sharedlib llvm available clang, missing ld64.lld
windows-x86_64 exe direct available x86_64-windows
windows-arm64 exe direct available aarch64-windows
linux-arm64 exe direct available aarch64-linux
linux-arm64 object direct available aarch64-linux-aapcs64-gilt-v1
linux-arm64 sharedlib direct available aarch64-linux-aapcs64-gilt-v1
windows-x86_64 sharedlib llvm available clang, missing lld-link
native module unsupported
web module javascript available node
web exe unsupported
wasm module c available clang, missing wasm-ld
wasm exe unsupported
"""
        routes = check_support.advertised("installed", listing)
        self.assertEqual(routes["native object direct"], "available")
        self.assertEqual(routes["macos-arm64 sharedlib llvm"], "missing")
        self.assertEqual(check_support.INSTALLED_ALL["all --emit object"], ("native object direct",))
        self.assertEqual(routes["wasm module c"], "missing")
        self.assertEqual(routes["web exe"], "unsupported")
        with self.assertRaisesRegex(ValueError, "native staticlib llvm"):
            check_support.advertised("installed", listing + "native staticlib llvm available clang\n")
        with self.assertRaisesRegex(ValueError, "web exe"):
            check_support.advertised("installed", listing.replace("web exe unsupported", ""))
