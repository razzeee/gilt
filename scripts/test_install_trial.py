import hashlib
import json
import os
from pathlib import Path
import select
import subprocess
import sys
import tarfile
import tempfile
import unittest

HERE = Path(__file__).resolve().parent
EXECUTABLES = set("""
baseline compiler driver editor elf gilt gilt-driver imperative lower modular named preview project projects
pure rebuild report response rules samples scan tables
""".split())
DATA = set("""
LICENSE application-native.mjs application-runtime.mjs application-starters.json application-web.mjs application.mjs json.js
baseline.gilt byte_classes.in compiler.gilt compiler.in docs.mjs driver.c driver.gilt editor.gilt elf.gilt
examples/eligibility.gilt examples/transfer.contracts.json examples/transfer.gilt identifier.gilt
http.c imperative.gilt integer.gilt lexer.gilt lower.gilt modular.gilt named.gilt native_io.c operator.gilt operator_pairs.in
package.mjs precedence.gilt precedence.in preview.gilt project.gilt projects.gilt punctuation.gilt pure.gilt
rebuild.gilt release.mjs report.gilt response.gilt rules.gilt runtime.c samples.gilt scalar.h scalar.mjs scalar.smt2
scan.gilt scan.in tables.gilt
""".split())
HOST = "x86_64-unknown-linux-gnu"
FIRST = "2026.12.0-alpha.1"
SECOND = "2026.12.0-alpha.2"


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


class TrialInstall(unittest.TestCase):
    def setUp(self):
        work = tempfile.TemporaryDirectory()
        self.addCleanup(work.cleanup)
        self.home = Path(work.name)
        self.prefix = self.home / "private prefix"
        self.prefix.mkdir(mode=0o700)
        self.active = self.prefix / "gilt"
        gh = self.home / "gh"
        gh.write_text('#!/bin/sh\ntest "$4" = --bundle && cat "$5"\n')
        gh.chmod(0o700)
        (self.home / "sitecustomize.py").write_text(
            "import os, platform\nplatform.libc_ver = lambda: ('glibc', os.environ['TEST_GLIBC'])\n")
        self.env = dict(HOME=str(self.home), PATH=f"{self.home}:{os.defpath}",
                        TMPDIR=str(self.home), PYTHONPATH=str(self.home), TEST_GLIBC="2.44")
        self.source = self.home / "source.tar.gz"
        self.source.write_bytes(b"fixture")
        self.trust = self.home / "trusted_root.jsonl"
        self.trust.write_bytes((HERE.parent / "tests/fixtures/release/root.jsonl").read_bytes())

    def package(self, version, *, minimum="2.44", required="2.38", extra=None, size=None, passed=7):
        root = self.home / f"gilt-{version}-{HOST}"
        (root / "examples").mkdir(parents=True)
        for name in EXECUTABLES | DATA:
            (root / name).write_bytes(b"fixture")
        for name in ("LICENSE", "examples/transfer.gilt"):
            (root / name).write_bytes((HERE.parent / name).read_bytes())
        (root / "gilt").write_text(f"""#!/bin/sh
case "$1" in
    --version) echo gilt {version} ;;
    samples) test -f "$2" && test "$PWD" = "$HOME" && echo 'examples passed: {passed}' ;;
    caches) echo "$GILT_NATIVE_CACHE"; echo "$GILT_PROOF_CACHE" ;;
    *) exit 1 ;;
esac
""")
        archive = self.home / (root.name + ".tar.gz")
        entries = {}
        with tarfile.open(archive, "w:gz") as tar:
            for path in root.rglob("*"):
                name = str(path.relative_to(root))
                if path.is_dir():
                    entries[name] = dict(type="directory", mode=0o755, size=0)
                else:
                    mode = 0o755 if name in EXECUTABLES else 0o644
                    entries[name] = dict(type="file", mode=mode, size=path.stat().st_size,
                                         sha256=sha(path))
                path.chmod(entries[name]["mode"])
                tar.add(path, f"{root.name}/{name}", recursive=False)
            if extra:
                extra.name = f"{root.name}/{extra.name}"
                tar.addfile(extra)
        if size:
            entries["gilt"]["size"] = size
        manifest = Path(f"{archive}.json")
        manifest.write_text(json.dumps(dict(
            name="gilt", route="c", version=version, revision="a" * 40, host=HOST,
            archive_sha256=sha(archive), entries=entries,
            runtime=dict(glibc_min=minimum, glibc_required=required))))
        subjects = [dict(name=p.name, digest=dict(sha256=sha(p)))
                    for p in (manifest, archive, self.source)]
        bundle = self.home / version
        bundle.write_text(json.dumps([dict(verificationResult=dict(
            signature=dict(certificate=dict(sourceRepositoryOwnerURI="https://github.com/test")),
            statement=dict(subject=subjects)))]))
        return [sys.executable, HERE / "verify_release.py", archive, self.source,
                "--bundle", bundle, "--root", self.trust, "--root-sha256",
                "8d795cfa1a3acd025a21b52312c5eb0ead53d4396034ccd8c77e8f61620414b6",
                "--publisher", "test", "--repository", "test/gilt",
                "--workflow", ".github/workflows/test.yml", "--revision", "a" * 40,
                "--version", version, "--target", HOST, "--prefix", self.prefix]

    def invoke(self, command, *args, error=None):
        result = subprocess.run([*command, *args], env=self.env, capture_output=True, text=True)
        if error:
            self.assertNotEqual(result.returncode, 0)
            self.assertIn(error, result.stderr)
        else:
            self.assertEqual(result.returncode, 0, result.stderr)
        return result.stdout.strip()

    def test_install_checks_support_even_when_symbols_need_only_2_38(self):
        command = self.package(FIRST)
        self.env["TEST_GLIBC"] = "2.43"
        self.invoke(command, error="requires glibc 2.44 or newer, found glibc 2.43")
        self.assertEqual(list(self.prefix.iterdir()), [])
        self.env["TEST_GLIBC"] = "2.45"
        self.invoke(command)

    def test_trial_requires_private_prefix_even_when_others_cannot_write(self):
        command = self.package(FIRST)
        self.prefix.chmod(0o755)
        self.invoke(command, error="private prefix")
        self.assertEqual(list(self.prefix.iterdir()), [])

    def test_extract_without_selecting(self):
        command = self.package(FIRST)
        executable = Path(self.invoke(command))
        self.assertEqual(executable, self.prefix / f"gilt-{FIRST}-{HOST}/gilt")
        self.assertEqual(self.invoke([executable], "--version"), f"gilt {FIRST}")
        self.assertFalse(os.path.lexists(self.active))
        self.invoke(command, error="already exists")

    def test_private_trial_selection_preserves_the_host_default(self):
        default = self.home / "gilt"
        default.write_text("#!/bin/sh\necho 'host compiler'\n")
        default.chmod(0o700)
        before = sha(default)
        command = self.package(FIRST)
        installed = self.invoke(command)
        self.assertEqual(self.invoke([installed], "--version"), f"gilt {FIRST}")
        self.assertEqual(self.invoke(["gilt"], "--version"), "host compiler")
        self.invoke(command, "--activate")
        self.assertEqual(self.invoke([self.active], "--version"), f"gilt {FIRST}")
        self.assertEqual(self.invoke(["gilt"], "--version"), "host compiler")
        self.assertEqual(sha(default), before)

    def test_select_switch_rollback_and_remove(self):
        protected = [self.prefix / name for name in ("project.gilt", "contracts.json", "other/gilt")]
        for path in protected:
            path.parent.mkdir(exist_ok=True)
            path.write_text(path.name)
        before = list(map(sha, protected))
        first, second = self.package(FIRST), self.package(SECOND)
        self.invoke(first)
        self.invoke(first, "--activate")
        installed = Path(self.invoke(second))
        self.assertEqual(self.invoke([self.active], "--version"), f"gilt {FIRST}")
        for key in ("GILT_NATIVE_CACHE", "GILT_PROOF_CACHE"):
            (self.home / key).mkdir()
            self.env[key] = str(self.home / key)
        caches = self.invoke([self.active], "caches").splitlines()
        self.invoke(second, "--activate")
        self.assertEqual(self.invoke([self.active], "--version"), f"gilt {SECOND}")
        other = self.invoke([self.active], "caches").splitlines()
        self.assertEqual(len(set(caches + other)), 4)
        for path in caches + other:
            self.assertTrue(Path(path).is_dir())
        self.invoke(second, "--remove", error="active version")
        self.invoke(first, "--activate")
        self.invoke(second, "--remove")
        self.assertFalse(installed.parent.exists())
        self.assertEqual(self.invoke([self.active], "--version"), f"gilt {FIRST}")
        self.assertEqual(list(map(sha, protected)), before)

    def test_missing_attestation_keeps_selection_project_and_trust(self):
        first, second = self.package(FIRST), self.package(SECOND)
        self.invoke(first)
        self.invoke(first, "--activate")
        project = self.prefix / "project.gilt"
        project.write_bytes((HERE.parent / "examples/transfer.gilt").read_bytes())
        before = (self.active.readlink(), sha(project), sha(self.trust))
        bundle = self.home / SECOND
        data = bundle.read_bytes()
        bundle.unlink()
        self.invoke(second, error="missing attestation bundle")
        self.assertFalse((self.prefix / f"gilt-{SECOND}-{HOST}").exists())
        bundle.touch()
        self.invoke(second, error="empty attestation bundle")
        bundle.write_bytes(data)
        installed = Path(self.invoke(second))
        bundle.unlink()
        for action in ("--activate", "--remove"):
            self.invoke(second, action, error="missing attestation bundle")
            self.assertTrue(installed.exists())
            self.assertEqual((self.active.readlink(), sha(project), sha(self.trust)), before)
            self.assertEqual(self.invoke([self.active], "--version"), f"gilt {FIRST}")

    def test_hard_linked_trial_launcher_blocks_activation(self):
        command = self.package(FIRST)
        installed = Path(self.invoke(command))
        self.invoke(command, "--activate")
        (self.home / "external").hardlink_to(installed.parent / ".gilt-run")
        self.invoke(command, "--activate", error="unexpected installed entry")

    def test_bad_upgrade_keeps_previous_selection(self):
        first = self.package(FIRST)
        self.invoke(first)
        self.invoke(first, "--activate")
        for i, (options, error) in enumerate([
            (dict(minimum="2.38"), "reviewed glibc minimum 2.44"),
            (dict(minimum="2.45"), "reviewed glibc minimum 2.44"),
            (dict(required="2.45"), "requires glibc 2.45"),
            (dict(size=2**62), "insufficient space"),
            (dict(extra=tarfile.TarInfo("../escape")), "unexpected entry"),
        ]):
            self.invoke(self.package(f"2026.12.{i+1}", **options), error=error)
            self.assertEqual(self.invoke([self.active], "--version"), f"gilt {FIRST}")
        second = self.package(SECOND, passed=6)
        installed = Path(self.invoke(second))
        self.invoke(second, "--activate", error="samples failed")
        self.assertEqual(self.invoke([self.active], "--version"), f"gilt {FIRST}")
        external = self.home / "external"
        external.hardlink_to(installed)
        self.invoke(second, "--remove", error="installed entry changed")
        self.assertTrue(installed.exists())

    def test_competing_switch_waits_for_interrupted_activation(self):
        first, second = self.package(FIRST), self.package(SECOND)
        self.invoke(first)
        self.invoke(first, "--activate")
        self.invoke(second)
        hook = HERE / "test_install_linux.py"

        def pause(command):
            process = subprocess.Popen(
                [sys.executable, "-u", hook, "switch", "pause", *command[1:], "--activate"],
                env=self.env, stdin=subprocess.PIPE, stderr=subprocess.PIPE, stdout=subprocess.PIPE)
            self.addCleanup(process.communicate)
            self.addCleanup(process.kill)
            return process

        def paused(process):
            self.assertTrue(select.select([process.stderr], [], [], 10)[0])
            self.assertEqual(process.stderr.readline(), b"paused\n")

        upgrade = pause(second)
        paused(upgrade)
        rollback = pause(first)
        self.assertFalse(select.select([rollback.stderr], [], [], 0.5)[0])
        upgrade.kill()
        upgrade.wait(timeout=10)
        paused(rollback)
        self.assertEqual(self.invoke([self.active], "--version"), f"gilt {FIRST}")
        rollback.communicate(timeout=10)
        self.assertEqual(rollback.returncode, 0)
        self.assertEqual(self.invoke([self.active], "--version"), f"gilt {FIRST}")
        self.invoke(second, "--activate")
        self.assertEqual(self.invoke([self.active], "--version"), f"gilt {SECOND}")

    def test_substitution_and_links_never_reach_activation(self):
        command = self.package(FIRST)
        archive = command[2]
        original = archive.read_bytes()
        archive.write_bytes(original + b"changed")
        self.invoke(command, error="mismatched attested SHA-256")
        self.assertEqual(list(self.prefix.iterdir()), [])
        archive.write_bytes(original)
        installed = Path(self.invoke(command))
        examples = installed.parent / "examples"
        examples.rename(self.home / "outside")
        examples.symlink_to(self.home / "outside")
        self.invoke(command, "--activate", error="installed entry changed")
        self.assertFalse(os.path.lexists(self.active))
