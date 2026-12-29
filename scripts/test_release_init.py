import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

import installed_coverage
import release_init


class ReleaseInit(unittest.TestCase):
    def setUp(self):
        work = tempfile.TemporaryDirectory()
        self.addCleanup(work.cleanup)
        self.root = Path(work.name)
        for name, text in release_init.PROJECT.items():
            path = self.root / "fixture" / name
            if text is None:
                path.mkdir(parents=True)
            else:
                path.write_text(text)
        for route in ("c", "direct"):
            stage = self.root / route
            stage.mkdir()
            for name in ("driver compiler scan pure elf lower scalar.h scalar.mjs scalar.smt2 "
                         "baseline native_io.c runtime.c project samples response report projects").split():
                (stage / name).write_text(route)
            driver = stage / "gilt-driver"
            driver.write_text(r'''#!/bin/sh
set -eu
base=${0%/*}/..
if [ "${2-}" = project ]; then cd project; fi
if [ -e gilt.json ]; then
    status=invalid code=2
    row='{"id":"init","phase":"command","status":"error","detail":"gilt.json already exists"}'
    human='error  command  init
gilt.json already exists'
else
    cp -R "$base/fixture/." .
    status=passed code=0
    row='{"id":"gilt.json","phase":"init","status":"passed"}'
    human='passed  init  gilt.json'
fi
args=$(printf ',"%s"' "$@")
summary='"schema_version":2,"event":"summary","command":"init","exit":'$code',"status":"'$status'","rerun":["gilt"'$args']'
if [ -f "$base/fault" ]; then . "$base/fault"; fi
case "$*" in
    *--jsonl) echo '{"schema_version":2,"event":"result","result":'"$row"'}'
              echo "{$summary}" ;;
    *--json) echo "{$summary,\"results\":[$row]}" ;;
    *) echo "$human"; echo "init: $status" ;;
esac
exit "$code"
''')
            driver.chmod(0o700)

    def check(self, success, direct="direct"):
        result = subprocess.run([sys.executable, release_init.__file__,
                                 "--c", self.root / "c/gilt-driver",
                                 "--direct", self.root / direct / "gilt-driver"], capture_output=True)
        self.assertEqual(result.returncode, 0 if success else 1, result.stderr)
        report = json.loads(result.stdout)
        self.assertIs(report["matches"], success)
        self.assertEqual(report["decision"], "NO SWITCH")
        return report

    def test_both_routes(self):
        report = self.check(True)
        self.assertEqual(set(report["stages"]), {"c", "direct"})
        forms = [key for key in installed_coverage.follow_up()["production"]
                 if key.startswith("init ") and "--help" not in key]
        self.assertEqual(len(forms), 6)
        for stage in report["stages"].values():
            self.assertCountEqual(
                [(case["argv"][1:], case["exit"]) for case in stage["cases"]],
                [(form.replace("[PATH]", path).split(), code)
                 for form in forms for path in ("", "project") for code in (0, 2)])

    def test_bad_output(self):
        for fault in (
            'if [ "$code" = 0 ]; then echo bad > contracts.json; fi',
            'if [ "$code" = 0 ]; then rm expected.gilt; ln -s src/main.gilt expected.gilt; fi',
            'human=wrong',
            r'summary="$summary,\"exit\":$code"',
            r'summary="\"event\":\"summary\",\"exit\":false"',
            'case "$*" in *--jsonl) echo "{$summary}";; esac',
        ):
            with self.subTest(fault=fault):
                (self.root / "fault").write_text(fault)
                self.check(False)

    def test_sentinel_replaced_with_identical_bytes(self):
        (self.root / "fault").write_text('if [ "$code" = 2 ]; then cp gilt.json new; mv new gilt.json; fi')
        self.check(False)

    def test_duplicate_route(self):
        self.check(False, direct="c")
