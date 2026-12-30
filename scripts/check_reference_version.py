import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest

from compiler_version import reference_version


ROOT = Path(__file__).resolve().parents[1]


def check_identifiers(help_report, check, modules):
    observed = {
        "edition": help_report["defaults"]["edition"],
        "legacy_file_schema": help_report["legacy_file_schema"],
        "schema_version": check["schema_version"],
        "abis": sorted((a["target"], a["abi"]) for a in modules["artifacts"]),
    }
    expected = {
        "edition": 1,
        "legacy_file_schema": 1,
        "schema_version": 2,
        "abis": [("wasm", "gilt-wasm-v1"), ("web", "gilt-js-v2")],
    }
    for key, value in expected.items():
        if observed[key] != value:
            raise ValueError(f"{key}: expected {value}, got {observed[key]}")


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

                def gilt(*args):
                    return subprocess.check_output([target / "debug/gilt", *args], cwd=work)

                self.assertEqual(gilt("--version"), expected)
                (Path(work) / "id.gilt").write_text("fn id(x: u8) -> u8 { x }\n")
                check_identifiers(
                    json.loads(gilt("help", "--json")),
                    json.loads(gilt("--cli-version", "2", "check", "id.gilt", "--json")),
                    json.loads(gilt("runtime", "id.gilt", "--emit", "module", "--out", "modules")),
                )
                project = Path(work) / "project"
                (project / "src").mkdir(parents=True)
                (Path(work) / "id.gilt").rename(project / "src/id.gilt")
                (project / "gilt.json").write_text(json.dumps({
                    "edition": 1, "sources": ["src"],
                    "verify": {"proof": "required", "contracts": "contracts.json"},
                }))
                report = json.loads(gilt("check", "project", "--json"))
                self.assertEqual(report["schema_version"], 2)
                self.assertEqual(report["status"], "passed")


if __name__ == "__main__":
    unittest.main()
