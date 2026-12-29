import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest

import installed_builds


SCRIPT = Path(__file__).with_name("release_web.py")
FULL = "build FILE --target TARGET"
MODULE = "web module javascript"


class ReleaseWeb(unittest.TestCase):
    def setUp(self):
        work = tempfile.TemporaryDirectory()
        self.addCleanup(work.cleanup)
        self.root = Path(work.name)
        self.c = self.stage("c")
        self.direct = self.stage("direct")

    def stage(self, name):
        stage = self.root / name
        stage.mkdir()
        for component in ("driver compiler scan pure elf lower scalar.h scalar.mjs scalar.smt2 "
                          "baseline native_io.c runtime.c project samples response report projects").split():
            (stage / component).write_text(name)
        driver = stage / "gilt-driver"
        driver.write_text("""#!/bin/sh
set -eu
stage=${0%/*}
case "$*" in
  "build release_integers.gilt --baseline trusted.json --target web --out app" | \
  "build release_integers.gilt --baseline trusted.json --target web --emit module --out app") ;;
  *) exit 2 ;;
esac
mkdir app
cp "$stage/module" app/program.mjs
digest() { sha256sum "$1" | cut -d' ' -f1; }
sed -e "s/SOURCE/$(digest release_integers.gilt)/" -e "s/TRUST/$(digest trusted.json)/" \
    -e "s/MODULE/$(digest app/program.mjs)/" "$stage/manifest" > app/build.json
if test -f "$stage/fault"; then . "$stage/fault"; fi
echo 'backend: javascript'
echo 'source proof: passed; certificate replay: not-run; startup: passed; execution and translation validation: not-run'
""")
        driver.chmod(0o700)
        (stage / "module").write_text("""
function checked(min, max) {
  return x => {
    if ((typeof max === "bigint" ? typeof x === "bigint" : Number.isInteger(x))
        && x >= min && x <= max) return x;
    throw RangeError();
  };
}
export const id_u8 = checked(0,255), id_i8 = checked(-128,127);
export const id_u16 = checked(0,65535), id_i16 = checked(-32768,32767);
export const id_u32 = checked(0,4294967295), id_i32 = checked(-2147483648,2147483647);
export const id_u64 = checked(0n,18446744073709551615n);
export const id_i64 = checked(-9223372036854775808n,9223372036854775807n);
""")
        idle = dict(execution="not-run", translation_validation="not-run", certificate_replay="not-run")
        manifest = dict(idle, source_proof={"status": "passed"}, executables_validated=False,
                        source_sha256="SOURCE", baseline_sha256="TRUST",
                        compiler_sha256=installed_builds.stage_digest(stage), artifacts=[
                            dict(idle, target="web", backend="javascript", path="program.mjs",
                                 startup="passed", sha256="MODULE", abi="gilt-js-v2", emit="module")])
        (stage / "manifest").write_text(json.dumps(manifest))
        return driver

    def compare(self, success=False, **env):
        result = subprocess.run([sys.executable, "-B", SCRIPT, "--c", self.c, "--direct", self.direct],
                                env=dict(os.environ, **env), capture_output=True, timeout=15)
        self.assertEqual(result.returncode, int(not success), (result.stderr, result.stdout[:1000]))
        report = json.loads(result.stdout)
        self.assertEqual(report["decision"], "NO SWITCH")
        self.assertEqual(report["matches"], success)
        return report

    def test_both_release_forms_check_all_eight_identities(self):
        report = self.compare(True)
        self.assertEqual(report["caller_sha256"], hashlib.sha256(
            SCRIPT.with_name("release_integers.mjs").read_bytes()).hexdigest())
        contracts = json.loads(report["inputs"]["trusted.json"])["functions"]
        self.assertEqual(set(contracts), {"id_" + t for t in "u8 i8 u16 i16 u32 i32 u64 i64".split()})
        for name, contract in contracts.items():
            self.assertEqual(contract, dict(parameters=[["x", name[3:]]], returns=name[3:],
                                            requires=[], ensures=["(result == x)"]))
        for route in ("c", "direct"):
            stage = report["stages"][route]
            for label in (FULL, MODULE):
                row = stage["cases"][label]
                self.assertEqual("--emit" in row["build"]["argv"], label == MODULE)
                self.assertEqual(row["caller"]["stdout"], "id_u8 id_i8 id_u16 id_i16 id_u32 id_i32 id_u64 id_i64\n")
                self.assertEqual(row["manifest"]["compiler_sha256"], installed_builds.stage_digest(self.root / route))

    def test_subset_never_replaces_failed_full_build(self):
        (self.direct.parent / "fault").write_text("""
if grep -q id_i8 release_integers.gilt; then
    echo 'use the native C backend for signed integers and u32' >&2
    exit 7
fi
""")
        stage = self.compare()["stages"]["direct"]
        for case in stage["cases"].values():
            self.assertEqual(case["build"]["exit"], 7)
            self.assertIn("signed integers", case["build"]["stderr"])
            self.assertIn("skipped", case["caller"])
            self.assertFalse(case["matches"])
        self.assertEqual(stage["diagnostic"]["caller"]["stdout"], "id_u8 id_u16 id_u64\n")
        self.assertTrue(stage["diagnostic"]["matches"])

    def test_require_two_distinct_stable_stages(self):
        direct = self.direct
        self.direct = self.root / "alias"
        self.direct.symlink_to(self.c)
        self.assertIn("distinct", self.compare()["error"])
        self.direct = shutil.copytree(self.c.parent, self.root / "copy") / "gilt-driver"
        self.assertIn("distinct", self.compare()["error"])
        self.direct = direct
        (direct.parent / "fault").write_text('echo altered > "$stage/scan"\n')
        stage = self.compare()["stages"]["direct"]
        self.assertNotEqual(stage["stage_sha256"], stage["after"]["stage_sha256"])
        self.assertFalse(stage["cases"][FULL]["matches"])

    def test_broken_shell_link_and_missing_driver_keep_other_route(self):
        (self.direct.parent / "gilt").symlink_to("missing")
        for driver in (self.direct, self.root / "missing"):
            self.direct = driver
            stages = self.compare()["stages"]
            self.assertTrue(stages["c"]["cases"][MODULE]["matches"])
            self.assertIn("skipped", stages["direct"]["cases"][FULL]["build"])

    def test_missing_node_keeps_build_evidence(self):
        tools = self.root / "tools"
        tools.mkdir()
        for name in ("git", "mkdir", "cp", "sed", "sha256sum", "cut"):
            (tools / name).symlink_to(shutil.which(name))
        report = self.compare(PATH=str(tools))
        self.assertIsNone(report["node"]["exit"])
        self.assertEqual(set(report["stages"]), {"c", "direct"})
        self.assert_builds_without_node(report)

    def test_malformed_node_path_keeps_both_stages_build_evidence(self):
        node = self.root / "node"
        node.write_text("#!/bin/sh\nprintf '%b\\n' \"$PROBE_PATH\"\n")
        node.chmod(0o700)
        for path in (r"/bad\000path", str(self.c.parent / "module")):
            with self.subTest(path=path):
                report = self.compare(PATH=f"{self.root}:{os.environ['PATH']}", PROBE_PATH=path)
                self.assertEqual(report["node"]["stdout"], path.replace(r"\000", "\0") + "\n")
                self.assert_builds_without_node(report)

    def assert_builds_without_node(self, report):
        for route in ("c", "direct"):
            stage = report["stages"][route]
            for row in (stage["cases"][FULL], stage["cases"][MODULE], stage["diagnostic"]):
                self.assertEqual(row["build"]["exit"], 0)
                self.assertEqual(row["manifest"]["compiler_sha256"], stage["stage_sha256"])
                self.assertEqual(row["caller"]["skipped"], "Node unavailable")
                self.assertFalse(row["matches"])

    def test_explicit_module_rejects_stale_outputs_and_changed_inputs(self):
        for fault in (
            "touch app/stale", "rm app/program.mjs", "echo changed >> app/program.mjs",
            'ln -sf "$stage/module" app/program.mjs', "echo changed > trusted.json",
            "echo changed > release_integers.gilt", "echo warning >&2",
        ):
            with self.subTest(fault=fault):
                (self.direct.parent / "fault").write_text(f'if test "$7" = --emit; then {fault}; fi\n')
                cases = self.compare()["stages"]["direct"]["cases"]
                self.assertTrue(cases[FULL]["matches"])
                self.assertFalse(cases[MODULE]["matches"])
                self.assertIn("skipped", cases[MODULE]["caller"])

    def test_invalid_outputs_keep_readable_build_evidence(self):
        module = hashlib.sha256((self.direct.parent / "module").read_bytes()).hexdigest()
        for fault, keep_module in (("mkdir app/extra", True),
                                   ('ln -sf "$stage/module" app/program.mjs', False)):
            with self.subTest(fault=fault):
                (self.direct.parent / "fault").write_text(fault + "\n")
                row = self.compare()["stages"]["direct"]["cases"][FULL]
                self.assertFalse(row["matches"])
                self.assertIn("skipped", row["caller"])
                self.assertEqual(row["manifest"]["artifacts"][0]["sha256"], module)
                expected = {"build.json": hashlib.sha256(row["manifest_raw"].encode()).hexdigest()}
                if keep_module:
                    expected["program.mjs"] = module
                self.assertEqual(row["digests"], expected)

    def test_invalid_caller_output_keeps_remaining_digests(self):
        module = self.direct.parent / "module"
        original = module.read_text()
        for name in ("extra", "program.mjs"):
            with self.subTest(name=name):
                module.write_text(original + f"""
import fs from "node:fs";
fs.rmSync("{name}", {{force: true}});
fs.symlinkSync("build.json", "{name}");
""")
                row = self.compare()["stages"]["direct"]["cases"][MODULE]
                self.assertEqual(row["caller"]["exit"], 0)
                self.assertFalse(row["matches"])
                self.assertEqual(row["after"], {k: v for k, v in row["digests"].items() if k != name})
                self.assertIn(name, row["error"])

    def test_manifest_binds_exact_files_stage_and_proof(self):
        path = self.direct.parent / "manifest"
        original = path.read_text()
        for old, new in (("SOURCE", "stale"), ("TRUST", "stale"), ("compiler_sha256", "compiler"),
                         ("gilt-js-v2", "gilt-js-v1"), ("javascript", "c"), ("passed", "failed"),
                         ("not-run", "passed"), ("false", "0"), ("{", '{"execution":"not-run",')):
            with self.subTest(old=old):
                path.write_text(original.replace(old, new, 1))
                row = self.compare()["stages"]["direct"]["cases"][FULL]
                self.assertFalse(row["matches"])
                self.assertIn("manifest_raw", row)
                self.assertIn("skipped", row["caller"])

    def test_real_caller_rejects_wrong_type_range_early_exit_and_mutation(self):
        path = self.direct.parent / "module"
        original = path.read_text()
        for fault in (original.replace("0n,18446744073709551615n", "0,18446744073709551615"),
                      original.replace("65535", "65536"), "process.exit(0);",
                      original + 'import fs from "node:fs"; fs.appendFileSync("build.json", " ");'):
            with self.subTest(fault=fault):
                path.write_text(fault)
                stage = self.compare()["stages"]["direct"]
                for row in [*stage["cases"].values(), stage["diagnostic"]]:
                    self.assertFalse(row["matches"])
                    self.assertIn("exit", row["caller"])

    def test_sibling_created_during_build_stops_later_invocations(self):
        (self.c.parent / "fault").write_text('ln -s missing "$stage/gilt"\n')
        stage = self.compare()["stages"]["c"]
        self.assertIn("skipped", stage["cases"][MODULE]["build"])
        self.assertIn("skipped", stage["diagnostic"]["build"])
