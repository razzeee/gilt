import hashlib
import io
import json
import os
from pathlib import Path
import subprocess
import sys
import tarfile
import tempfile
import unittest

from linux_manifest import PACKAGE_FILES


class LinuxInstall(unittest.TestCase):
    def setUp(self):
        work = tempfile.TemporaryDirectory()
        self.addCleanup(work.cleanup)
        self.root = Path(work.name)
        self.env = dict(os.environ, HOME=work.name, SSH_AUTH_SOCK="", LC_ALL="C")
        self.prefix = self.root / "user prefix"
        self.prefix.mkdir(mode=0o700)
        self.keep = self.prefix / "project"
        self.keep.write_bytes(b"trusted")
        self.keep.chmod(0o640)
        self.host = "x86_64-unknown-linux-gnu"
        self.name = f"gilt-1.0.0-{self.host}"
        self.destination = self.prefix / self.name
        self.archive = self.root / (self.name + ".tar.gz")
        self.key = self.root / "publisher"
        subprocess.run(["ssh-keygen", "-q", "-t", "ed25519", "-N", "", "-f", self.key],
                       check=True, env=self.env)
        self.signers = self.root / "allowed_signers"
        self.signers.write_text("gilt " + self.key.with_suffix(".pub").read_text())

    def reject(self, reason, extra=None, minimum="2.17", size=None, prefix=None,
               compiler=b"#!/bin/sh\necho gilt 1.0.0\n"):
        entries = {}
        with tarfile.open(self.archive, "w:gz") as package:
            for name in sorted(PACKAGE_FILES | {"bootstrap"}):
                member = tarfile.TarInfo(f"{self.name}/{name}")
                if extra and member.name == extra.name:
                    continue
                if name == "bootstrap":
                    member.type = tarfile.DIRTYPE
                    member.mode = 0o755
                    entries[name] = dict(type="directory", mode=member.mode, size=0)
                    package.addfile(member)
                else:
                    data = compiler if name == "gilt" else b"sample"
                    member.size = len(data)
                    member.mode = 0o755 if name in {"gilt", "bootstrap/gilt"} else 0o644
                    entries[name] = dict(type="file", mode=member.mode, size=len(data),
                                         sha256=hashlib.sha256(data).hexdigest())
                    package.addfile(member, io.BytesIO(data))
            if extra:
                package.addfile(extra)
                entries[extra.name.split("/", 1)[1]] = dict(
                    type="file", mode=extra.mode, size=0, sha256=hashlib.sha256(b"").hexdigest()
                )
        if size:
            entries["gilt"]["size"] = size
        manifest = self.archive.with_suffix(".gz.json")
        manifest.write_text(json.dumps(dict(
            name="gilt", version="1.0.0", revision="a" * 40, host=self.host,
            runtime=dict(glibc_min=minimum), entries=entries,
            archive_sha256=hashlib.sha256(self.archive.read_bytes()).hexdigest(),
        )))
        subprocess.run(["ssh-keygen", "-q", "-Y", "sign", "-f", self.key,
                        "-n", "gilt-release", manifest], check=True, env=self.env)
        result = subprocess.run([
            sys.executable, Path(__file__).with_name("verify_linux.py"), self.archive,
            "--allowed-signers", self.signers, "--revision", "a" * 40,
            "--host", self.host, "--prefix", prefix or self.prefix,
        ], env=self.env, capture_output=True, text=True)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn(reason, result.stderr)
        self.assertEqual(self.keep.read_bytes(), b"trusted")
        self.assertEqual(self.keep.stat().st_mode & 0o777, 0o640)
        self.assertEqual(self.prefix.stat().st_mode & 0o777, 0o700)
        self.assertFalse((self.destination / "gilt").exists())

    def test_existing_empty_directory(self):
        self.destination.mkdir()
        before = self.destination.stat()
        self.reject("already exists")
        self.assertEqual(before.st_ino, self.destination.stat().st_ino)

    def test_destination_created_during_version_check(self):
        self.env["DESTINATION"] = str(self.destination)
        self.reject("File exists", compiler=b'#!/bin/sh\nmkdir "$DESTINATION"\necho gilt 1.0.0\n')
        self.assertEqual(list(self.destination.iterdir()), [])

    def test_symlink_in_prefix(self):
        link = self.root / "link"
        link.symlink_to(self.prefix)
        self.reject("prefix", prefix=link)

    def test_incompatible_runtime(self):
        self.reject("requires glibc", minimum="999.0")

    def test_insufficient_space(self):
        self.reject("insufficient space", size=2**62)

    def test_signed_escape(self):
        self.reject("unexpected entry", extra=tarfile.TarInfo(f"{self.name}/../../project"))

    def test_signed_link(self):
        link = tarfile.TarInfo(f"{self.name}/licenses.txt")
        link.type = tarfile.SYMTYPE
        link.linkname = "gilt"
        self.reject("unexpected file type", extra=link)
