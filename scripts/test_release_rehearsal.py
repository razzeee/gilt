import hashlib
import json
from pathlib import Path
import tempfile
import unittest

from release_hosts import qualifies


def encode(value):
    return (json.dumps(value, sort_keys=True) + "\n").encode()


def sha(data):
    return hashlib.sha256(data).hexdigest()


class Fixture:
    required = {
        "inventory": "test-builder", "grants": "test-rights-holder",
        "review": "test-reviewer", "clean_rebuild": "test-builder",
        "independent_rebuild": "test-second-host", "upgrade": "test-installer",
        "provenance": "test-publisher",
    }

    def __init__(self, version):
        changes = {"test-1": b"Initial test payload\n", "test-2": b"Corrected test payload\n"}
        self.version = version
        self.payload = f"Synthetic payload {version}\n".encode()
        self.manifest = encode(dict(version=version, host="x86_64-unknown-linux-gnu",
                                    revision="a" * 40, archive_sha256=sha(self.payload)))
        self.candidate = json.loads(self.manifest) | {"manifest_sha256": sha(self.manifest)}
        self.assets = {
            "x86_64.fixture": self.payload,
            "manifest.json": self.manifest,
            "NOTICES": b"Synthetic grant: local fixture use only.\n",
            "SUPPORT": b"Simulated native x86_64-unknown-linux-gnu\n",
            "VERIFY": b"Compare release.json with the separate test approval by SHA-256.\n"
                      b"Check each listed file by SHA-256. Reject withdrawn versions.\n",
            "CHANGES": changes[version],
            "LIMITS": b"Simulation only. No compiler, real host results or signatures.\n",
        }
        self.release = encode(dict(version=version, publisher="test-publisher",
                                   files={k: sha(v) for k, v in self.assets.items()}))

    def evidence(self):
        records = {
            name: dict(result="passed", identity=identity, release_sha256=sha(self.release))
            for name, identity in self.required.items()
        }
        records["hosts"] = [
            dict(self.candidate, mode="native", clean=True, install="passed",
                 offline="passed", bootstrap="passed"),
            dict(host="aarch64-unknown-linux-gnu", mode="unavailable"),
        ]
        return records

    def publish(self, root, evidence, authorization):
        if authorization != dict(owner="test-owner", action="local-rehearsal",
                                 release_sha256=sha(self.release)):
            raise ValueError("authorization")
        manifest = json.loads(self.release)
        if manifest["version"] != self.version or self.assets.keys() != manifest["files"].keys():
            raise ValueError("release inventory")
        for name, data in self.assets.items():
            if sha(data) != manifest["files"][name]:
                raise ValueError(name)
        for check, identity in self.required.items():
            record = evidence.get(check, {})
            if (record.get("result") != "passed" or record.get("identity") != identity
                    or record.get("release_sha256") != authorization["release_sha256"]):
                raise ValueError(check)
        if not any(qualifies(self.candidate, run) for run in evidence.get("hosts", [])):
            raise ValueError("host")
        destination = root / self.version
        destination.mkdir(mode=0o700)
        for name, data in (self.assets | {"release.json": self.release}).items():
            (destination / name).write_bytes(data)


def withdraw(version, reason):
    with version.with_suffix(".withdrawn").open("x", encoding="utf-8") as record:
        record.write(reason)


def retrieve(version, approval):
    withdrawal = version.with_suffix(".withdrawn")
    if withdrawal.exists():
        raise ValueError(f"withdrawn: {withdrawal.read_text(encoding='utf-8')}")
    files = {path.name: path.read_bytes() for path in version.iterdir()}
    if hashlib.sha256(files["release.json"]).hexdigest() != approval["release_sha256"]:
        raise ValueError("release.json")
    release = json.loads(files["release.json"])
    if release["publisher"] != "test-publisher" or release["version"] != version.name:
        raise ValueError("release identity")
    if set(files) != set(release["files"]) | {"release.json"}:
        raise ValueError("download inventory")
    for name, digest in release["files"].items():
        if hashlib.sha256(files[name]).hexdigest() != digest:
            raise ValueError(name)
    return files


class ReleaseRehearsal(unittest.TestCase):
    def setUp(self):
        private = tempfile.TemporaryDirectory()
        self.addCleanup(private.cleanup)
        self.root = Path(private.name)
        self.first = dict(owner="test-owner", action="local-rehearsal",
                          release_sha256="d821153820dc3036288f1175fbae916771605c7fd282364da47dd0177f18a4a6")
        self.second = dict(owner="test-owner", action="local-rehearsal",
                           release_sha256="2c5a3d9a132071c9c67136411d66f9ce4a19a5de6c23960d643091d835ea7651")

    def test_require_separate_authorization_before_creating_a_version(self):
        trial = Fixture("test-1")
        for approval in (None, self.second, dict(self.first, owner="test-reviewer"),
                         dict(self.first, action="review")):
            with self.assertRaisesRegex(ValueError, "authorization"):
                trial.publish(self.root, trial.evidence(), approval)
            self.assertEqual(list(self.root.iterdir()), [])
        records = trial.evidence()
        trial.assets["NOTICES"] = b""
        with self.assertRaisesRegex(ValueError, "NOTICES"):
            trial.publish(self.root, records, self.first)
        self.assertEqual(list(self.root.iterdir()), [])

    def test_builder_cannot_supply_the_independent_comparison(self):
        trial = Fixture("test-1")
        records = trial.evidence()
        records["independent_rebuild"] = records["clean_rebuild"]
        with self.assertRaisesRegex(ValueError, "independent_rebuild"):
            trial.publish(self.root, records, self.first)
        self.assertEqual(list(self.root.iterdir()), [])

    def test_retrieve_only_the_tested_platform(self):
        trial = Fixture("test-1")
        trial.publish(self.root, trial.evidence(), self.first)
        version = self.root / "test-1"
        self.assertEqual(version.stat().st_mode & 0o777, 0o700)
        files = retrieve(version, self.first)
        self.assertEqual(set(files), {
            "release.json", "x86_64.fixture", "manifest.json", "NOTICES",
            "SUPPORT", "VERIFY", "CHANGES", "LIMITS",
        })
        self.assertEqual(files["SUPPORT"], b"Simulated native x86_64-unknown-linux-gnu\n")
        self.assertEqual(files["x86_64.fixture"], b"Synthetic payload test-1\n")
        self.assertEqual(json.loads(files["manifest.json"])["archive_sha256"],
                         hashlib.sha256(files["x86_64.fixture"]).hexdigest())

    def test_substitution_even_with_a_rewritten_manifest(self):
        trial = Fixture("test-1")
        trial.publish(self.root, trial.evidence(), self.first)
        version = self.root / "test-1"
        (version / "x86_64.fixture").write_bytes(b"substitute")
        with self.assertRaisesRegex(ValueError, "x86_64.fixture"):
            retrieve(version, self.first)
        path = version / "release.json"
        release = json.loads(path.read_bytes())
        release["files"]["x86_64.fixture"] = sha(b"substitute")
        path.write_bytes(encode(release))
        with self.assertRaisesRegex(ValueError, "release.json"):
            retrieve(version, self.first)

    def test_withdraw_without_replacing_history(self):
        trial = Fixture("test-1")
        trial.publish(self.root, trial.evidence(), self.first)
        version = self.root / "test-1"
        original = retrieve(version, self.first)
        with self.assertRaises(FileExistsError):
            trial.publish(self.root, trial.evidence(), self.first)
        withdraw(version, "Incorrect test data")
        with self.assertRaises(FileExistsError):
            withdraw(version, "Changed reason")
        with self.assertRaises(FileExistsError):
            trial.publish(self.root, trial.evidence(), self.first)
        replacement = Fixture("test-2")
        replacement.publish(self.root, replacement.evidence(), self.second)
        files = retrieve(self.root / "test-2", self.second)
        self.assertEqual(files["x86_64.fixture"], b"Synthetic payload test-2\n")
        with self.assertRaisesRegex(ValueError, "withdrawn: Incorrect test data"):
            retrieve(version, self.first)
        self.assertEqual({p.name: p.read_bytes() for p in version.iterdir()}, original)

    def test_require_passing_evidence_for_these_bytes(self):
        trial = Fixture("test-1")
        for check in ("inventory", "grants", "review", "clean_rebuild",
                      "independent_rebuild", "upgrade", "provenance"):
            for result in (None, "failed", "stale"):
                with self.subTest(check=check, result=result):
                    records = trial.evidence()
                    if result is None:
                        del records[check]
                    elif result == "failed":
                        records[check]["result"] = "failed"
                    else:
                        records[check]["release_sha256"] = "0" * 64
                    with self.assertRaisesRegex(ValueError, check):
                        trial.publish(self.root, records, self.first)
                    self.assertEqual(list(self.root.iterdir()), [])
        records = trial.evidence()
        records["hosts"][0]["manifest_sha256"] = "0" * 64
        with self.assertRaisesRegex(ValueError, "host"):
            trial.publish(self.root, records, self.first)
        self.assertEqual(list(self.root.iterdir()), [])
