import copy
import hashlib
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

import compare_installed
import installed_builds
import release_inventory


class SourceIdentity(unittest.TestCase):
    def test_trial_identity_covers_committed_inputs_without_historical_approval(self):
        paths = ("src", "skills/gilt/SKILL.md", "Cargo.toml", "Cargo.lock", "build.rs",
                 "vendor", "bootstrap/elf.gilt", "bootstrap/precedence.in", "bootstrap/scan.in",
                 "docs/language.md", "VERSION")

        def git(*args):
            return subprocess.check_output(["git", *args], cwd=release_inventory.ROOT)

        revision = git("rev-parse", "HEAD").decode().strip()
        identity = release_inventory.trial_source_identity()
        self.assertEqual(identity["revision"], revision)
        self.assertEqual(identity["compiler_version"], git("show", "HEAD:VERSION").decode().strip())
        self.assertEqual(identity["source_sha256"], hashlib.sha256(
            git("ls-tree", revision, *paths)).hexdigest())
        self.assertNotIn("source_revision", identity)
        with self.assertRaisesRegex(ValueError, "production sources differ"):
            release_inventory.inventory()

    def test_trial_rejects_dirty_inputs_and_committed_version_conflicts(self):
        with tempfile.TemporaryDirectory() as work:
            root = Path(work)

            def git(*args):
                subprocess.run(["git", "-c", "user.name=test", "-c", "user.email=test@example.org",
                                *args], cwd=root, check=True)

            git("init", "-q")
            inputs = []
            for name in release_inventory.SOURCE_PATHS:
                path = root / name
                if name in ("src", "vendor"):
                    path /= "input"
                inputs.append(path)
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_bytes((release_inventory.ROOT / name).read_bytes()
                                 if name in ("Cargo.toml", "Cargo.lock", "VERSION") else b"input")
            git("add", ".")
            git("commit", "-qm", "Trial inputs")
            with patch.object(release_inventory, "ROOT", root):
                release_inventory.trial_source_identity()
                for path in inputs:
                    with self.subTest(path=path):
                        path.write_bytes(b"dirty")
                        with self.assertRaisesRegex(ValueError, "production sources differ"):
                            release_inventory.trial_source_identity()
                        git("restore", path)
                lock = root / "Cargo.lock"
                lock.write_text('[[package]]\nname = "gilt"\nversion = "2001.1.0"\n')
                git("commit", "-qam", "Conflicting committed lockfile")
                with self.assertRaisesRegex(ValueError, "Cargo.lock"):
                    release_inventory.trial_source_identity()
                git("restore", "--source=HEAD^", "Cargo.lock")
                version = root / "VERSION"
                original = version.read_bytes()
                version.write_text("2001.1.0\n")
                git("commit", "-qam", "Conflicting committed version")
                with self.assertRaisesRegex(ValueError, "Cargo.toml"):
                    release_inventory.trial_source_identity()
                git("update-index", "--assume-unchanged", "VERSION")
                version.write_bytes(original)
                with self.assertRaisesRegex(ValueError, "VERSION"):
                    release_inventory.trial_source_identity()

    def test_scanner_inputs_are_protected_but_script_edits_are_allowed(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            def git(*args):
                return subprocess.check_output(["git", "-c", "user.name=test", "-c",
                                                "user.email=test@example.org", *args], cwd=root)
            git("init", "-q")
            (root / "bootstrap").mkdir()
            (root / "scripts").mkdir()
            tables = [root / "bootstrap" / name for name in ("precedence.in", "scan.in")]
            for table in tables:
                table.write_bytes((release_inventory.ROOT / "bootstrap" / table.name).read_bytes())
            git("add", "bootstrap")
            git("commit", "-qm", "Original tables")
            revision = git("rev-parse", "HEAD").decode().strip()
            with patch.object(release_inventory, "ROOT", root), patch.object(
                    release_inventory, "SOURCE_REVISION", revision):
                original = release_inventory.source_identity()
                (root / "scripts/test.py").write_text("pass\n")
                git("add", "scripts")
                git("commit", "-qm", "Change scripts")
                current = release_inventory.source_identity()
                self.assertEqual(original["source_sha256"], current["source_sha256"])
                self.assertNotEqual(original["revision"], current["revision"])
                for table in tables:
                    table.write_text("changed")
                    with self.assertRaises(ValueError):
                        release_inventory.source_identity()
                    git("commit", "-qam", "Change table")
                    with self.assertRaises(ValueError):
                        release_inventory.source_identity()
                    git("revert", "--no-edit", "HEAD")


class HistoricalInventory(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        work = tempfile.TemporaryDirectory()
        cls.addClassCleanup(work.cleanup)
        root = Path(work.name)
        subprocess.run(["git", "clone", "-q", "--shared", "--no-checkout",
                        release_inventory.ROOT, root], check=True)
        subprocess.run(["git", "reset", "-q", release_inventory.SOURCE_REVISION], cwd=root, check=True)
        paths = [path for path in release_inventory.SOURCE_PATHS if path != "VERSION"]
        subprocess.run(["git", "checkout", "--", *paths], cwd=root, check=True)
        cls.enterClassContext(patch.object(release_inventory, "ROOT", root))

    def test_added_version_invalidates_historical_inventory(self):
        version = release_inventory.ROOT / "VERSION"
        self.addCleanup(version.unlink)
        version.write_text("2027.1.0\n")
        with self.assertRaisesRegex(ValueError, "production sources differ"):
            release_inventory.inventory()

    def test_validate_only_current_unexecuted_inventory(self):
        report = json.loads(json.dumps(release_inventory.inventory()))
        release_inventory.validate(report)
        self.assertEqual(report["source_revision"], "00c98953767549dbf133ae5fb34121e8273cddfd")
        self.assertEqual(report["revision"], report["source_revision"])
        self.assertEqual(report["source_sha256"],
                         "df1044af21ef375d2b182fc77d5ab55bb0871cf08ae4cbc41e6901398f0a2b7d")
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
                        matches = [group[replacement] for group in report["rows"].values()
                                   if replacement in group]
                        self.assertEqual([item["change"] for item in matches], ["new"])
                else:
                    self.assertEqual(row["stages"], {"c": "untested", "direct": "untested"})
                    self.assertTrue(row["observation"].strip())
        self.assertEqual(report["rows"]["production"]["--help"]["change"], "revised")
        self.assertCountEqual(report["rows"]["rejections"]["Wasm non-scalar source"]["replacements"],
                              ["build FILE --target wasm (record)", "build --target wasm with .vts"])

    def test_release_boundaries(self):
        rows = release_inventory.inventory()["rows"]
        for route in ("--backend direct", "--emit module", "--emit sharedlib", "--verify"):
            check = rows["rejections"][f"runtime {route} with nested lists"]["observation"]
            self.assertIn("runtime-proof" if route == "--verify" else "runtime-target", check)
            self.assertIn("read_lists", check)
        for service, declarations in (("file", ("file_create", "file_replace")), ("stream", ("stderr",))):
            check = rows["production"][f"runtime FILE --backend c with std.v1.{service}"]["observation"]
            for name in declarations:
                self.assertIn(name, check)
        for target, terms in (
            ("native sharedlib direct", ("256", "Option<i8>", "Result<i8, u8>", "sign", "255", "unchanged")),
            ("wasm module wasm", ("256", "u16", "i32", "u32", "i64", "u64", ">>> 0", "BigInt.asUintN", "trap")),
        ):
            for term in terms:
                self.assertIn(term, rows["targets"][target]["observation"])
        for target in ("native C", "web", "wasm"):
            self.assertIn("256", rows["production"][f"{target} checked conversions"]["observation"])
            self.assertIn("conversion-range", rows["rejections"][f"{target} unchecked narrowing"]["observation"])
        self.assertIn("f64", rows["rejections"]["unsupported symbolic domain"]["observation"])

    def test_bad_source_keeps_character_columns_and_byte_offsets_distinct(self):
        rejects = release_inventory.inventory()["rows"]["rejections"]
        for route in ("prove", "baseline", "contract-compare old", "contract-compare new",
                      "contract-quality", "contract-alternatives examples", "chunk candidate"):
            self.assertIn("bad.gilt:2:5", rejects[f"{route} invalid UTF-8"]["observation"])
            self.assertIn("[24,25)", rejects[f"{route} invalid UTF-8 --json"]["observation"])
        self.assertIn("solver_queries", rejects["prove invalid UTF-8 --json"]["observation"])
        self.assertIn("checked", rejects["audit invalid UTF-8"]["observation"])
        self.assertNotIn("audit invalid UTF-8 --json", rejects)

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


class ReleaseInventory(unittest.TestCase):
    def test_release_byte_report_requires_both_combined_builds_and_callers(self):
        def stage(name, fault=""):
            directory = root / name
            directory.mkdir(exist_ok=True)
            for component in ("driver compiler scan pure elf lower scalar.h scalar.mjs scalar.smt2 "
                              "baseline native_io.c runtime.c project samples response report projects").split():
                (directory / component).write_text(name)
            driver = directory / "gilt-driver"
            driver.write_text("""#!/bin/sh
set -eu
test "$*" = "build identity.gilt --baseline trusted.json --target native --target web --out app"
cp -r "${0%/*}/outputs" app
echo 'target: native; backend: c; startup: passed'
echo 'target: web; backend: javascript; startup: passed'
echo 'source proof: passed; certificate replay: not-run; execution and translation validation: not-run'
""" + ("echo broken >&2; exit 1\n" if fault == "build" else ""))
            driver.chmod(0o700)
            out = directory / "outputs"
            out.mkdir(exist_ok=True)
            (out / "program.c").write_text("")
            native = out / "program"
            native.write_text("#!/bin/sh\ncut -d' ' -f1\n" if fault == "native" else "#!/bin/sh\ncut -d' ' -f2\n")
            native.chmod(0o700)
            web = out / "program.mjs"
            web.write_text("export function identity(x) {"
                           + ("return x;" if fault == "web" else
                              "if(Number.isInteger(x) && x>=0 && x<=255) return x; throw Error();") + "}")
            idle = dict(execution="not-run", translation_validation="not-run", certificate_replay="not-run")
            def digest(data):
                return hashlib.sha256(data).hexdigest()

            manifest = dict(idle, source_proof={"status": "passed"}, executables_validated=False,
                            source_sha256=digest(installed_builds.IDENTITY.encode()),
                            baseline_sha256=digest(installed_builds.SHARED["trusted.json"].encode()),
                            compiler_sha256=installed_builds.stage_digest(directory), artifacts=[
                                dict(idle, target="native", backend="c", path="program", startup="passed",
                                     sha256=digest(native.read_bytes())),
                                dict(idle, target="web", backend="javascript", path="program.mjs", startup="passed",
                                     sha256=digest(web.read_bytes()), abi="gilt-js-v2", emit="module")])
            if fault in ("compiler", "baseline"):
                manifest[fault + "_sha256"] = "0" * 64
            (out / "build.json").write_text(json.dumps(manifest))
            if fault == "missing":
                web.unlink()
            return driver

        with tempfile.TemporaryDirectory() as work:
            root = Path(work)
            c = stage("c")
            for fault in ("", "build", "missing", "native", "web", "compiler", "baseline", "same"):
                with self.subTest(fault=fault):
                    direct = c if fault == "same" else stage("direct", fault)
                    result = subprocess.run([sys.executable, "-B", Path(__file__).with_name("release_bytes.py"),
                                             "--c", c, "--direct", direct], capture_output=True, timeout=10)
                    self.assertEqual(result.returncode, int(bool(fault)), result.stderr)
                    report = json.loads(result.stdout)
                    self.assertEqual(report["decision"], "NO SWITCH")
                    self.assertEqual(report["matches"], not fault)
                    for route, driver in (("c", c), ("direct", direct)):
                        row = report["stages"][route]
                        self.assertEqual(row["stage_sha256"], installed_builds.stage_digest(driver.parent))
                        if not fault:
                            for target in ("native", "web"):
                                self.assertEqual(row[target]["stdout"], "".join(f"{n}\n" for n in range(256)))
                                self.assertEqual(row[target]["stderr"], "")
                    if fault == "build":
                        self.assertEqual(row["build"]["stderr"], "broken\n")
                    if fault == "web":
                        self.assertIn("AssertionError", row["web"]["stderr"])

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
