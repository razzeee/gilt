import copy
import json
from pathlib import Path
import subprocess
import tempfile
import unittest

import compare_installed
import release_inventory


class ReleaseInventory(unittest.TestCase):
    def test_validate_only_current_unexecuted_inventory(self):
        report = json.loads(json.dumps(release_inventory.inventory()))
        release_inventory.validate(report)
        self.assertEqual(report["source_revision"], "6f6d379dd6a7e9be63b62f60cb7775602ee3b982")
        self.assertEqual(report["revision"], subprocess.check_output(
            ["git", "rev-parse", "HEAD"], text=True).strip())
        for key in ("source_revision", "revision", "source_sha256", "pinned_revision"):
            with self.subTest(key=key), self.assertRaises(ValueError):
                release_inventory.validate({**report, key: "3ba8704b"})
        for path, replacement in (
            (("production", "help"), None),
            (("production", "runtime FILE --review FILE --out DIR"), None),
            (("production", "check FILE", "observation"), None),
            (("targets", "native sharedlib llvm", "observation"), " "),
            (("targets", "web module javascript", "observation"), "Call byte identity with BigInt."),
            (("rejections", "Wasm non-scalar source", "replacements"), []),
            (("rejections", "baseline repeated --view", "stages", "direct"), "passing"),
        ):
            altered = copy.deepcopy(report)
            node = altered["rows"]
            for key in path[:-1]:
                node = node[key]
            if replacement is None:
                del node[path[-1]]
            else:
                node[path[-1]] = replacement
            with self.subTest(path=path), self.assertRaises(ValueError):
                release_inventory.validate(altered)

    def test_accounts_for_every_pinned_expectation_without_importing_results(self):
        report = release_inventory.inventory()
        self.assertEqual(report["decision"], "NO SWITCH")
        self.assertEqual(report["pinned_revision"], "3ba8704bca6c9e6160d8b2c20406d68f8b2422aa")
        pinned = compare_installed.inventory()
        del pinned["standalone"]
        self.assertEqual(report["rows"].keys(), pinned.keys())
        for group, old in pinned.items():
            rows = report["rows"][group]
            self.assertEqual({name for name, row in rows.items() if row["change"] != "new"}, old.keys())
            for row in rows.values():
                if row["change"] == "superseded":
                    self.assertTrue(row["replacements"])
                    for replacement in row["replacements"]:
                        self.assertEqual(rows[replacement]["change"], "new")
                else:
                    self.assertEqual(row["stages"], {"c": "untested", "direct": "untested"})
                    self.assertTrue(row["observation"].strip())
        self.assertEqual(report["rows"]["production"]["--help"]["change"], "revised")

    def test_release_routes_and_negative_controls(self):
        rows = release_inventory.inventory()["rows"]
        commands = rows["production"]
        for prefix, count in (("baseline FILE --out FILE --view FILE", 8),
                              ("runtime FILE --review FILE --out DIR", 9)):
            self.assertEqual(sum(name.startswith(prefix) for name in commands), count)
        self.assertIn("native sharedlib llvm", rows["targets"])
        self.assertIn("runtime FILE --review FILE --out DIR --verify --baseline FILE --backend direct",
                      commands)
        self.assertIn("build FILE --target native --emit sharedlib --backend c --view FILE", commands)
        for old in ("--view without scalar web", "Wasm non-scalar source"):
            self.assertEqual(rows["rejections"][old]["change"], "superseded")
        for name in ("runtime review mismatch in io_limits", "runtime review mismatch in artifacts[0].abi",
                     "runtime --emit sharedlib with i32", "runtime --emit module with string",
                     "build --target wasm with .vts", "build --view with native sharedlib llvm",
                     "runtime --backend direct with std.v1.file", "baseline repeated --view"):
            self.assertIn("no publication", rows["rejections"][name]["observation"])
        for group, name in (("production", "build FILE --target TARGET"),
                            ("production", "build FILE --target TARGET ..."),
                            ("targets", "web module javascript")):
            row = rows[group][name]
            self.assertEqual(row["change"], "revised")
            self.assertIn("Number", row["observation"])
            self.assertIn("BigInt", row["observation"])

    def test_distinguishes_native_library_and_runtime_abis(self):
        rows = release_inventory.inventory()["rows"]
        self.assertIn("gilt_c_v1_", rows["targets"]["native sharedlib c"]["observation"])
        self.assertIn("ABI 2", rows["production"]["runtime FILE --emit sharedlib"]["observation"])
        self.assertIn("gilt-js-v2", rows["production"]["runtime FILE --emit module"]["observation"])
        self.assertIn("build native and web with u32", rows["rejections"])
        self.assertIn("runtime --verify with std.v1.output", rows["production"])

    def test_mixed_target_caller_requires_number_bytes(self):
        caller = Path(__file__).with_name("release_integers.mjs").resolve()
        with tempfile.TemporaryDirectory() as directory:
            module = Path(directory) / "program.mjs"
            for kind in ("number", "bigint"):
                module.write_text("export function identity(x) {"
                                  f"if (typeof x !== '{kind}' || x < 0 || x > 255 || x == 0.5) throw Error();"
                                  "return x; }")
                result = subprocess.run(["node", caller, "--byte", module], capture_output=True, timeout=5)
                self.assertEqual(result.returncode == 0, kind == "number", result.stderr)

    def test_release_caller_detects_wrong_integer_abi_and_missing_range_checks(self):
        caller = Path(__file__).with_name("release_integers.mjs").resolve()
        with tempfile.TemporaryDirectory() as directory:
            module = Path(directory) / "program.mjs"
            for fault in ("", "byte_bigint", "wide_number", "wrap", "bad_result"):
                with self.subTest(fault=fault):
                    source = []
                    for ty, low, high in (
                        ("u8", 0, 255), ("i8", -128, 127), ("u16", 0, 65535), ("i16", -32768, 32767),
                        ("u32", 0, 4294967295), ("i32", -2147483648, 2147483647),
                        ("i64", -9223372036854775808, 9223372036854775807), ("u64", 0, 18446744073709551615),
                    ):
                        big = ty in ("i64", "u64")
                        if (fault, ty) in (("byte_bigint", "u8"), ("wide_number", "u64")):
                            big = not big
                        valid = "typeof x === 'bigint'" if big else "Number.isInteger(x)"
                        if fault != "wrap" or ty != "i16":
                            valid += f" && x >= {low}n && x <= {high}n"
                        result = "x === 123 ? 0 : x" if fault == "bad_result" and ty == "u8" else "x"
                        source.append(f"export function id_{ty}(x) {{ if ({valid}) return {result}; throw Error(); }}")
                    module.write_text("\n".join(source))
                    result = subprocess.run(["node", caller, module], capture_output=True, timeout=5)
                    self.assertEqual(result.returncode == 0, not fault, result.stderr)
