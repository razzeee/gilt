import errno
import hashlib
import io
import json
import os
from pathlib import Path
import runpy
import select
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
        for key in ("GILT_NATIVE_CACHE", "GILT_PROOF_CACHE"):
            self.env.pop(key, None)
        self.prefix = self.root / "user prefix"
        self.prefix.mkdir(mode=0o700)
        self.keep = self.prefix / "project"
        self.keep.write_bytes(b"trusted")
        self.keep.chmod(0o640)
        self.host = "x86_64-unknown-linux-gnu"
        self.select("1.0.0")
        self.key = self.root / "publisher"
        subprocess.run(["ssh-keygen", "-q", "-t", "ed25519", "-N", "", "-f", self.key],
                       check=True, env=self.env)
        self.signers = self.root / "allowed_signers"
        self.signers.write_text("gilt " + self.key.with_suffix(".pub").read_text())

    def select(self, version):
        self.version = version
        self.name = f"gilt-{version}-{self.host}"
        self.destination = self.prefix / self.name
        self.archive = self.root / (self.name + ".tar.gz")

    def package(self, extra=None, minimum="2.17", size=None, compiler=None, seed=None, inputs=None):
        if compiler is None:
            compiler = f"""#!/bin/sh
case "$1" in
    --version) echo gilt {self.version} ;;
    samples) test -f "$2" && echo '1 tests passed. Examples only' ;;
    caches) printf '%s\\n' "$GILT_NATIVE_CACHE" "$GILT_PROOF_CACHE" ;;
    *) exit 1 ;;
esac
""".encode()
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
                    if name == "LICENSE":
                        data = (Path(__file__).resolve().parents[1] / "LICENSE").read_bytes()
                    if name == "bootstrap/gilt" and seed is not None:
                        data = seed
                    if inputs and name in inputs:
                        data = inputs[name]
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
            name="gilt", version=self.version, revision="a" * 40, host=self.host,
            runtime=dict(glibc_min=minimum), entries=entries,
            archive_sha256=hashlib.sha256(self.archive.read_bytes()).hexdigest(),
        )))
        self.sign(manifest)

    def sign(self, manifest):
        Path(f"{manifest}.sig").unlink(missing_ok=True)
        subprocess.run(["ssh-keygen", "-q", "-Y", "sign", "-f", self.key,
                        "-n", "gilt-release", manifest], check=True, env=self.env)

    def command(self, *options, prefix=None):
        return [
            sys.executable, Path(__file__).with_name("verify_linux.py"), self.archive,
            "--allowed-signers", self.signers, "--revision", "a" * 40,
            "--host", self.host, "--prefix", prefix or self.prefix, *options,
        ]

    def verify(self, *options, prefix=None):
        return subprocess.run(self.command(*options, prefix=prefix), env=self.env,
                              capture_output=True, text=True)

    def test_reference_activation_preserves_existing_hard_links(self):
        self.package()
        self.assertEqual(self.verify().returncode, 0)
        for name in ("gilt", ".gilt-run"):
            (self.root / name).hardlink_to(self.destination / name)
            result = self.verify("--activate")
            self.assertEqual(result.returncode, 0, result.stderr)

    def reject(self, reason, prefix=None, **options):
        self.package(**options)
        result = self.verify(prefix=prefix)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn(reason, result.stderr)
        self.assertEqual(self.keep.read_bytes(), b"trusted")
        self.assertEqual(self.keep.stat().st_mode & 0o777, 0o640)
        self.assertEqual(self.prefix.stat().st_mode & 0o777, 0o700)
        self.assertFalse((self.destination / "gilt").exists())

    def active(self, version):
        output = subprocess.check_output([self.prefix / "gilt", "--version"], env=self.env)
        self.assertEqual(output, f"gilt {version}\n".encode())

    def succeed(self, *options):
        result = self.verify(*options)
        self.assertEqual(result.returncode, 0, result.stderr)

    trial_seed = b"""#!/bin/sh
set -eu
test "$1" = bootstrap
mkdir "$2"
cat > "$2/gilt-driver" <<'EOF'
#!/bin/sh
test "$1" = samples && test -f "$2" && echo 'examples passed: 1'
EOF
chmod +x "$2/gilt-driver"
"""

    def test_trial_leaves_same_version_active_and_project_untouched(self):
        self.package()
        self.succeed()
        self.succeed("--activate")
        active = self.prefix / "gilt"
        before = active.lstat()
        self.package(seed=self.trial_seed)
        result = self.verify("--trial")
        self.assertEqual(result.returncode, 0, result.stderr)
        trial = self.prefix / ("trial-" + self.name)
        driver = trial / "stage/gilt-driver"
        self.assertEqual(result.stdout.splitlines()[-1], str(driver))
        self.assertEqual(subprocess.check_output([driver, "samples", trial / "unions.gilt"]),
                         b"examples passed: 1\n")
        self.assertNotEqual(self.verify("--trial").returncode, 0)
        self.assertEqual(active.lstat(), before)
        self.active(self.version)
        self.assertEqual(self.keep.read_bytes(), b"trusted")

    def test_failed_trial_never_publishes_a_stage(self):
        for fault, reason in [
            (b"exit 1", "trial bootstrap failed"),
            (b'printf "#!/bin/sh\\necho wrong\\n" > "$2/gilt-driver"', "trial sample failed"),
            (b'ln -s missing "$2/gilt"', "unexpected installed shell"),
        ]:
            with self.subTest(fault=fault):
                self.package(seed=self.trial_seed + fault)
                result = self.verify("--trial")
                self.assertNotEqual(result.returncode, 0)
                self.assertIn(reason, result.stderr)
                self.assertEqual(list(self.prefix.iterdir()), [self.keep])

    def hosts(self, *options, script=Path(__file__).with_name("release_hosts.py")):
        return subprocess.run([
            sys.executable, script, self.archive,
            "--allowed-signers", self.signers, "--revision", "a" * 40,
            "--host", self.host, *options,
        ], env=self.env, capture_output=True, text=True)

    qualification_seed = b"""#!/bin/sh
set -eu
test "$1" = bootstrap
mkdir "$2"
cat > "$2/gilt-driver" <<'EOF'
#!/bin/sh
set -eu
case "$1" in
    samples) test -f "$2" && echo 'examples passed: 1' ;;
    build)
        test "$2" = --list-targets
        case "$0" in */prefix/trial-*/stage/gilt-driver) ;; *) exit 1 ;; esac
        echo 'verification available z3'
        echo 'native exe c available gcc'
        echo 'native exe direct available x86_64-linux' ;;
    rebuild)
        test "$3 $4" = '--backend c'
        test ! -e prefix/trial-*/stage
        mkdir "$2"
        cp "$0" "$2/gilt-driver" ;;
    *) exit 1 ;;
esac
EOF
chmod +x "$2/gilt-driver"
"""

    def trial_options(self, **changes):
        manifest = Path(f"{self.archive}.json").read_bytes()
        receipt = self.root / "stages.json"
        record = dict(host=self.host, revision="a" * 40,
                      archive_sha256=hashlib.sha256(self.archive.read_bytes()).hexdigest(),
                      manifest_sha256=hashlib.sha256(manifest).hexdigest(),
                      stages=dict(c=dict(backend="c", installation_sha256="c" * 64)))
        receipt.write_text(json.dumps(record | changes))
        return ("--trial", "--receipt", receipt, "--receipt-sha256",
                hashlib.sha256(receipt.read_bytes()).hexdigest())

    def run_trial(self, seed, guidance=b"reviewed guidance\n", *, clean=False, substitute=False,
                  rollback_only=False):
        skill = self.root / "SKILL.md"
        skill.write_bytes(guidance)
        inputs = {}
        if b'cat > "$2/driver.c"' in seed:
            setup, script = seed.split(b'cat > "$2/driver.c" <<\'EOF\'\n')
            driver, tail = script.split(b"\nEOF\n", 1)
            inputs["bootstrap/driver.gilt"] = b'print("gilt samples SOURCE");\n'
            if not substitute:
                inputs["bootstrap/driver.c"] = driver
                seed = setup + tail
        self.package(seed=seed, inputs=inputs, compiler=b"""#!/bin/sh
case "$1" in
    --version) echo gilt 1.0.0 ;;
    samples) test -f "$2" && echo '1 tests passed. Examples only' ;;
    skills) echo 'reviewed guidance' ;;
    *) exit 1 ;;
esac
""")
        options = (*self.trial_options(), "--run", "native", "--skills", skill)
        if rollback_only:
            self.assertFalse(clean)
            self.host_script()
            script = self.root / "rollback.py"
            script.write_text("""from unittest.mock import patch
import release_hosts
with patch.object(release_hosts, "check_source_edit"):
    raise SystemExit(release_hosts.main())
""")
            return self.hosts(*options, script=script)
        return self.hosts(*options, *(["--clean"] if clean else []))

    def test_self_copying_shell_cannot_qualify_as_a_compiler(self):
        result = self.run_trial(self.qualification_seed)
        self.assertEqual(result.returncode, 1, result.stderr)
        run, = json.loads(result.stdout)
        self.assertIs(run["clean"], False)
        self.assertEqual(run["kind"], "trial")
        self.assertEqual(run["trial"], "failed", result.stderr)
        self.assertEqual(run["targets"], "skipped")
        evidence = self.root / "trial.json"
        evidence.write_text(result.stdout)
        result = self.hosts(*self.trial_options(), evidence)
        self.assertEqual(result.returncode, 1, result.stderr)
        self.assertEqual(json.loads(result.stdout)["qualified_hosts"], [])

    def stage_seed(self):
        return b"""#!/bin/sh
set -eu
umask 077
mkdir "$2"
for file in bootstrap/*; do
    case "$file" in bootstrap/gilt|bootstrap/native_strings.*) continue ;; esac
    cp "$file" "$2/"
done
echo '#include <setjmp.h>
static _Thread_local jmp_buf failure;
static _Noreturn void trap(void) { longjmp(failure, 1); }' >> "$2/native_io.c"
cat bootstrap/native_strings.h bootstrap/native_strings.c >> "$2/native_io.c"
gcc -DPREFIX="\\"${PWD%/*/*}\\"" -x c -o "$2/gilt-driver" - <<'EOF'
#include <stdlib.h>
#include <unistd.h>
#include <stdio.h>
#include <string.h>
int main(int argc, char **argv) {
    if (strstr(argv[0], "/program")) {
        unsigned long long x;
        while (scanf("0 %llu ", &x) == 1) printf("%d\\n", x > 4294967296ULL);
        return 0;
    }
    char *args[argc+4];
    setenv("prefix", PREFIX, 1);
    args[0] = "/bin/sh";
    args[1] = "-c";
    args[2] = ". \\"${0%/*}/driver.c\\"";
    for (int i=0; i<=argc; i++) args[i+3] = argv[i];
    execv(args[0], args);
    return 1;
}
EOF
for tool in compiler project scan rules tables pure named elf lower baseline samples response report projects imperative preview editor rebuild modular driver; do
    cp "$2/gilt-driver" "$2/$tool"
done
cat > "$2/driver.c" <<'EOF'
set -eu
case "$1" in
    --help) exec "${0%/*}/driver" ;;
    samples) test -f "$2" && echo 'examples passed: 1' ;;
    build)
        if test "$2" != --list-targets; then
            if /bin/grep -q '{x>4294967295}' "$2"; then
                echo "gilt: $2: counterexample: high at bytes 29..51: result==(x>4294967296)" >&2
                echo 'x=4294967296' >&2
                exit 1
            fi
            /bin/mkdir "$8"
            /bin/cp "$0" "$8/program"
            exit 0
        fi
        echo 'verification available z3'
        echo 'native exe c available gcc'
        echo 'native exe direct available x86_64-linux' ;;
    rebuild)
        test "$3 $4" = '--backend c'
        /bin/cp -R "${0%/*}" "$2"
        /bin/sh "$2/driver.c" compile "$2" ;;
    compile)
        umask 077
        gcc -I"$2" -x c -o "$2/driver" - <<'C'
#include <stdio.h>
#define print puts
int main(void) {
#include "driver.gilt"
}
C
        ;;
    *) exit 1 ;;
esac
EOF
/bin/sh "$2/driver.c" compile "$2"
"""

    def test_trial_rejects_substituted_stage_input(self):
        (self.root / "z3").symlink_to("/bin/false")
        self.env["PATH"] = f"{self.root}:{self.env['PATH']}"
        result = self.run_trial(self.stage_seed(), clean=True, substitute=True)
        self.assertEqual(result.returncode, 1, result.stderr)
        run, = json.loads(result.stdout)
        self.assertEqual(run["trial"], "failed")
        self.assertIn("driver.c", result.stderr)
        self.assertEqual(run["targets"], "skipped")

    def test_trial_rejects_build_with_wrong_answers(self):
        result = self.run_trial(self.stage_seed().replace(b'cp "$0"', b'cp /bin/true'))
        run, = json.loads(result.stdout)
        self.assertEqual(run["sample"], "failed", result.stderr)
        self.assertIn("program output", result.stderr)

    def test_trial_requires_a_working_solver(self):
        (self.root / "z3").symlink_to("/bin/false")
        self.env["PATH"] = f"{self.root}:{self.env['PATH']}"
        result = self.run_trial(self.stage_seed())
        self.assertEqual(json.loads(result.stdout)[0]["targets"], "failed", result.stderr)

    def test_trial_rejects_driver_that_accepts_faulty_body(self):
        result = self.run_trial(self.stage_seed().replace(b"if /bin/grep", b"if false && /bin/grep"))
        run, = json.loads(result.stdout)
        self.assertEqual(run["sample"], "failed", result.stderr)

    def test_trial_requires_confirmed_boundary_witness(self):
        seed = self.stage_seed()
        for broken in (seed.replace(b"counterexample:", b"could not confirm counterexample:"),
                       seed.replace(b"x=4294967296", b"x=42949672960"),
                       seed.replace(b"x=4294967296", b"")):
            with self.subTest(seed=broken[-600:]):
                result = self.run_trial(broken)
                self.assertEqual(json.loads(result.stdout)[0]["sample"], "failed", result.stderr)

    def test_rebuilt_driver_cannot_delegate_to_previous_compilers(self):
        seed = self.stage_seed()
        for path in ("relocated/gilt-driver", "prefix/gilt", '"$prefix"/trial-*/bootstrap/gilt',
                     '"$prefix"/trial-*/gilt', '"$prefix"/gilt-*/gilt'):
            with self.subTest(path=path):
                delegate = f'case "$0" in */rebuilt/*) exec {path} "$@" ;; esac'.encode()
                result = self.run_trial(seed.replace(b"samples) ", b"samples) " + delegate + b"; "))
                run, = json.loads(result.stdout)
                self.assertEqual(run["rebuild"], "failed", result.stderr)
                self.assertIn("exit status 127", result.stderr)

    def test_trial_rejects_self_copy_even_with_signed_inputs(self):
        seed = self.stage_seed().replace(b'/bin/sh "$2/driver.c" compile "$2" ;;', b': ;;')
        result = self.run_trial(seed)
        run, = json.loads(result.stdout)
        self.assertEqual(run["rebuild"], "failed", result.stderr)
        self.assertIn("source edit", result.stderr)
        self.assertEqual(run["rollback"], "skipped")

    def test_trial_rejects_duplicate_tools_even_if_help_changes(self):
        result = self.run_trial(self.stage_seed())
        run, = json.loads(result.stdout)
        self.assertEqual(run["rebuild"], "failed", result.stderr)
        self.assertIn("duplicate stage tools", result.stderr)

    def test_trial_rejects_distinct_counterfeit_tools(self):
        seed = self.stage_seed().replace(b'cp "$2/gilt-driver" "$2/$tool"',
                                         b'cp /bin/true "$2/$tool"; echo "$tool" >> "$2/$tool"')
        result = self.run_trial(seed, clean=True)
        self.assertEqual(result.returncode, 1, result.stdout)
        run, = json.loads(result.stdout)
        self.assertEqual(run["rebuild"], "failed", result.stderr)
        self.assertIn("trusted C stage", result.stderr)

    def test_trial_rejects_changed_binary_with_stale_help(self):
        seed = self.stage_seed().replace(b'exec "${0%/*}/driver"', b"echo 'gilt samples SOURCE'")
        result = self.run_trial(seed)
        run, = json.loads(result.stdout)
        self.assertEqual(run["rebuild"], "failed", result.stderr)
        self.assertIn("did not apply the samples help edit", result.stderr)

    def test_rehearsal_checks_rollback_after_isolated_rebuild(self):
        result = self.run_trial(self.stage_seed(), rollback_only=True)
        run, = json.loads(result.stdout)
        self.assertFalse(run["clean"])
        self.assertEqual(run["rollback"], "passed", result.stderr)

    def test_broken_trial_seed_and_published_failures_leave_no_pass(self):
        seed = self.stage_seed()

        def during_listing(command):
            listing = b"        echo 'verification available z3'"
            return seed.replace(listing, b"        " + command + b"\n" + listing)

        for step, broken in (
            ("trial", b"#!/bin/sh\nexit 1\n"),
            ("targets", seed.replace(b"available gcc", b"missing gcc")),
            ("sample", seed.replace(b"samples)", b'samples) case "$0" in */trial-*) exit 1;; esac;')),
            ("trial", seed + b'rm "$2/compiler"\n'),
            ("trial", seed + b'chmod 600 "$2/driver"\n'),
            ("trial", seed + b'chmod 700 "$2/driver.c"\n'),
            ("trial", seed + b'ln -sf driver "$2/compiler"\n'),
            ("trial", seed + b'cp bootstrap/gilt "$2/compiler"\n'),
            ("rebuild", seed.replace(b'/bin/cp -R', b'exit 0; /bin/cp -R')),
            ("rebuild", seed.replace(b'"$2" ;;', b'"$2"; /bin/touch "$2/extra" ;;')),
            ("rollback", during_listing(b"touch prefix/project/new")),
            ("rollback", during_listing(b'touch "${0%/stage/*}/bootstrap/new"')),
            ("rollback", during_listing(b"rm prefix/gilt")),
        ):
            with self.subTest(step=step):
                result = self.run_trial(broken, rollback_only=step == "rollback")
                self.assertEqual(result.returncode, 1, result.stderr)
                run, = json.loads(result.stdout)
                self.assertEqual(run[step], "failed", result.stderr)
                if step != "rollback":
                    self.assertEqual(run["rollback"], "skipped")
        result = self.run_trial(seed, b"other guidance\n")
        self.assertEqual(json.loads(result.stdout)[0]["skills"], "failed")

    def test_trial_matrix_requires_separate_clean_native_results(self):
        self.package()
        options = self.trial_options()
        evidence = self.root / "trial.json"
        manifest = self.archive.with_suffix(".gz.json")
        signed = dict(host=self.host, revision="a" * 40, date="2026-01-21", mode="native",
                      clean=True, archive_sha256=hashlib.sha256(self.archive.read_bytes()).hexdigest(),
                      manifest_sha256=hashlib.sha256(manifest.read_bytes()).hexdigest())
        production = dict(signed, install="passed", offline="passed", bootstrap="passed")
        passed = dict(signed, kind="trial", installation_sha256="c" * 64,
                      previous="passed", trial="passed", targets="passed",
                      sample="passed", skills="passed", rebuild="passed", rollback="passed")
        records = [dict(passed, **change) for change in (
            dict(mode="translated"), dict(mode="emulated"), dict(clean=False),
            dict(revision="b" * 40), dict(archive_sha256="0" * 64),
            dict(manifest_sha256="0" * 64), dict(rollback="failed"),
            dict(installation_sha256="d" * 64),
        )]
        records.append({k: v for k, v in passed.items() if k != "installation_sha256"})
        evidence.write_text(json.dumps(records))
        result = self.hosts(*options, evidence)
        self.assertEqual(result.returncode, 1, result.stderr)
        self.assertEqual(json.loads(result.stdout)["qualified_hosts"], [])
        evidence.write_text(json.dumps(records + [passed]))
        result = self.hosts(*options, evidence)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(json.loads(result.stdout)["qualified_hosts"], [self.host])
        self.assertEqual(self.hosts(evidence).returncode, 2)
        for field in ('"clean":false', '"nested":{"a":1,"a":2}', '"extra":NaN',
                      '"extra":Infinity', '"extra":-Infinity', '"extra":1e999',
                      '"nested":[-1e999]'):
            with self.subTest(field=field):
                evidence.write_text(json.dumps([passed]).replace("{", "{" + field + ",", 1))
                result = self.hosts(*options, evidence)
                self.assertEqual(result.returncode, 2, result.stderr)
                self.assertEqual(result.stdout, "")
        for invalid in (production, dict(passed, sample="failed"), dict(passed, kind="production")):
            evidence.write_text(json.dumps([passed, invalid]))
            self.assertEqual(self.hosts(*options, evidence).returncode, 2)
        evidence.write_text(json.dumps([passed]))
        self.signers.write_text("")
        self.assertIn("signature verification failed", self.hosts(*options, evidence).stderr)

    def test_trial_requires_authenticated_candidate_and_c_route(self):
        self.package()
        evidence = self.root / "trial.json"
        evidence.write_text("[]")
        options = self.trial_options()
        self.assertEqual(self.hosts("--trial", evidence).returncode, 2)
        (self.root / "stages.json").write_text("{}")
        self.assertIn("receipt SHA-256 mismatch", self.hosts(*options, evidence).stderr)
        for change in (dict(host="other-linux-gnu"), dict(revision="b" * 40),
                       dict(archive_sha256="a" * 64), dict(manifest_sha256="a" * 64),
                       dict(stages=dict(c=dict(backend="direct", installation_sha256="c" * 64)))):
            with self.subTest(change=change):
                result = self.hosts(*self.trial_options(**change), evidence)
                self.assertEqual(result.returncode, 2, result.stderr)

    def test_only_clean_native_evidence_for_this_archive_qualifies(self):
        self.package()
        manifest = self.archive.with_suffix(".gz.json")
        candidate = dict(host=self.host, revision="a" * 40,
                         manifest_sha256=hashlib.sha256(manifest.read_bytes()).hexdigest(),
                         archive_sha256=hashlib.sha256(self.archive.read_bytes()).hexdigest())
        passed = dict(candidate, date="2026-01-21", mode="native", clean=True,
                      install="passed", offline="passed", bootstrap="passed")
        records = [dict(passed, **change) for change in (
            dict(revision="b" * 40), dict(archive_sha256="0" * 64),
            dict(host="aarch64-unknown-linux-gnu"), dict(mode="translated"),
            dict(mode="emulated"), dict(clean=False),
            dict(install="failed", offline="skipped", bootstrap="skipped"),
            dict(offline="failed", bootstrap="skipped"), dict(bootstrap="failed"),
        )]
        records.extend(dict(host=self.host, date="2025-01-21", mode=mode)
                       for mode in ("cross-built", "unavailable"))
        evidence = self.root / "runs.json"
        evidence.write_text(json.dumps(records))
        result = self.hosts(evidence)
        self.assertEqual(result.returncode, 1, result.stderr)
        report = json.loads(result.stdout)
        self.assertEqual(report["qualified_hosts"], [])
        self.assertEqual(report["evidence"], records)
        evidence.write_text(json.dumps(records + [passed]))
        result = self.hosts(evidence)
        self.assertEqual(result.returncode, 0, result.stderr)
        report = json.loads(result.stdout)
        self.assertEqual(report["candidate"], candidate)
        self.assertEqual(report["qualified_hosts"], [self.host])
        self.assertEqual(report["evidence"], records + [passed])
        self.archive.write_bytes(b"replacement")
        result = self.hosts(evidence)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("archive_sha256 mismatch", result.stderr)
        self.assertEqual(result.stdout, "")

    def test_malformed_host_evidence_invalidates_the_matrix(self):
        self.package()
        evidence = self.root / "runs.json"
        manifest = self.archive.with_suffix(".gz.json")
        passed = dict(host=self.host, date="2026-01-21", mode="native", clean=True,
                      revision="a" * 40, install="passed", offline="passed", bootstrap="passed",
                      archive_sha256=hashlib.sha256(self.archive.read_bytes()).hexdigest(),
                      manifest_sha256=hashlib.sha256(manifest.read_bytes()).hexdigest())
        for field, change in (
            ("host", dict(mode="unavailable", host=None)), ("host", dict(host=" ")),
            ("host", dict(host="unknown")),
            ("mode", dict(mode="virtual")), ("mode", dict(mode=None)),
            ("date", dict(date="20260121")), ("date", dict(date="2026-02-29")),
            ("revision", dict(mode="translated", revision="abc")),
            ("archive_sha256", dict(mode="emulated", archive_sha256=None)),
            ("manifest_sha256", dict(manifest_sha256=None)), ("clean", dict(clean="true")),
            ("install", dict(install="unknown")), ("offline", dict(offline=None)),
            ("bootstrap", dict(offline="failed")), ("install", dict(mode="cross-built")),
        ):
            with self.subTest(change=change):
                invalid = {k: v for k, v in dict(passed, **change).items() if v is not None}
                evidence.write_text(json.dumps([passed, invalid]))
                result = self.hosts(evidence)
                self.assertEqual(result.returncode, 2, result.stderr)
                self.assertIn(f"evidence[1].{field}", result.stderr)
                self.assertEqual(result.stdout, "")

    def host_script(self):
        for name in ("release_hosts.py", "verify_linux.py", "linux_manifest.py", "trial_stages.py"):
            (self.root / name).write_bytes(Path(__file__).with_name(name).read_bytes())
        return self.root / "release_hosts.py"

    def test_record_host_stops_after_first_failure(self):
        script = self.host_script()
        (self.root / "check_linux_offline.py").write_text(
            "from pathlib import Path\nPath(__file__).with_name('offline').touch()\nexit(1)\n"
        )
        (self.root / "check-linux-archive.sh").write_text('touch "$(dirname "$0")/bootstrap"\n')
        for minimum, expected in (
            ("999.0", ("failed", "skipped", "skipped")),
            ("2.17", ("passed", "failed", "skipped")),
        ):
            with self.subTest(minimum=minimum):
                self.package(minimum=minimum)
                result = self.hosts("--run", "native", "--clean", script=script)
                self.assertEqual(result.returncode, 1, result.stderr)
                run, = json.loads(result.stdout)
                self.assertEqual((run["install"], run["offline"], run["bootstrap"]), expected)
                self.assertEqual((self.root / "offline").exists(), minimum == "2.17")
                self.assertFalse((self.root / "bootstrap").exists())
                evidence = self.root / "runs.json"
                evidence.write_text(result.stdout)
                matrix = self.hosts(evidence)
                self.assertEqual(matrix.returncode, 1, matrix.stderr)
                self.assertEqual(json.loads(matrix.stdout)["qualified_hosts"], [])

    def test_record_host_checks_in_a_fresh_prefix(self):
        self.package()
        script = self.host_script()
        (self.root / "check_linux_offline.py").write_text(r"""
import subprocess, sys
from pathlib import Path
assert subprocess.check_output([Path(sys.argv[1]) / 'gilt', '--version']) == b'gilt 1.0.0\n'
""")
        bootstrap = self.root / "check-linux-archive.sh"
        bootstrap.write_text("exit 1\n")
        result = self.hosts("--run", "native", "--clean", script=script)
        self.assertEqual(result.returncode, 1, result.stderr)
        run, = json.loads(result.stdout)
        self.assertEqual(run["install"], "passed")
        self.assertEqual(run["offline"], "passed")
        self.assertEqual(run["bootstrap"], "failed")
        bootstrap.write_text('test "$1" = --bootstrap-only && test -f "$2"\n')
        result = self.hosts("--run", "native", script=script)
        self.assertEqual(result.returncode, 1, result.stderr)
        run, = json.loads(result.stdout)
        self.assertIs(run["clean"], False)
        self.assertEqual(run["bootstrap"], "passed")
        result = self.hosts("--run", "native", "--clean", script=script)
        self.assertEqual(result.returncode, 0, result.stderr)
        evidence = self.root / "runs.json"
        evidence.write_text(result.stdout)
        matrix = self.hosts(evidence)
        self.assertEqual(matrix.returncode, 0, matrix.stderr)
        self.assertEqual(json.loads(matrix.stdout)["qualified_hosts"], [self.host])
        manifest = self.archive.with_suffix(".gz.json")
        metadata = json.loads(manifest.read_bytes())
        metadata["runtime"]["glibc_min"] = "999.0"
        manifest.write_text(json.dumps(metadata))
        self.sign(manifest)
        matrix = self.hosts(evidence)
        self.assertEqual(matrix.returncode, 1, matrix.stderr)
        report = json.loads(matrix.stdout)
        self.assertEqual(report["qualified_hosts"], [])
        self.assertEqual(report["candidate"]["manifest_sha256"],
                         hashlib.sha256(manifest.read_bytes()).hexdigest())

    def prepare_upgrade(self):
        baseline = self.prefix / "contracts.json"
        baseline.write_bytes(b"reviewed")
        self.trusted = {path: hashlib.sha256(path.read_bytes()).digest()
                        for path in (self.keep, baseline)}
        self.package()
        self.succeed()
        self.succeed("--activate")
        self.select("2.0.0")
        self.package()
        self.succeed()

    def check_selection(self, version):
        self.active(version)
        for path, digest in self.trusted.items():
            self.assertEqual(hashlib.sha256(path.read_bytes()).digest(), digest, path)
        directory = self.prefix / f"gilt-{version}-{self.host}"
        manifest = json.loads((self.root / (directory.name + ".tar.gz.json")).read_text())
        for name, entry in manifest["entries"].items():
            if entry["type"] == "file":
                self.assertEqual(hashlib.sha256((directory / name).read_bytes()).hexdigest(),
                                 entry["sha256"], name)

    def activation_command(self, phase, fault):
        return [sys.executable, "-u", __file__, phase, fault, *self.command("--activate")[1:]]

    def test_interrupted_upgrade(self):
        self.prepare_upgrade()
        for phase in ("workspace", "launcher", "sample", "version", "samples",
                      "runner", "link", "switch", "cleanup"):
            with self.subTest(phase=phase):
                result = subprocess.run(self.activation_command(phase, "exit"),
                                        env=self.env, capture_output=True, text=True)
                self.assertEqual(result.returncode, 75, result.stderr)
                self.check_selection("2.0.0" if phase == "cleanup" else "1.0.0")
        self.succeed("--activate")
        self.check_selection("2.0.0")

    def test_upgrade_out_of_space(self):
        self.prepare_upgrade()
        for phase in ("workspace", "launcher", "sample", "runner", "link", "switch"):
            with self.subTest(phase=phase):
                result = subprocess.run(self.activation_command(phase, "full"),
                                        env=self.env, capture_output=True, text=True)
                self.assertEqual(result.returncode, 1, result.stderr)
                self.assertIn(os.strerror(errno.ENOSPC), result.stderr)
                self.check_selection("1.0.0")
        self.succeed("--activate")
        self.check_selection("2.0.0")

    def paused_activation(self, phase):
        process = subprocess.Popen(self.activation_command(phase, "pause"), env=self.env,
                                   stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                   stderr=subprocess.PIPE, text=True)
        self.enterContext(process)
        self.addCleanup(process.kill)
        self.assertTrue(select.select([process.stdout], [], [], 5)[0])
        self.assertTrue(process.stdout.readline().startswith("Verified "))
        return process

    def wait_for_pause(self, process):
        self.assertTrue(select.select([process.stderr], [], [], 5)[0])
        self.assertEqual(process.stderr.readline(), "paused\n")

    def test_competing_activations(self):
        self.prepare_upgrade()
        self.select("3.0.0")
        self.package()
        self.succeed()
        self.select("2.0.0")
        first = self.paused_activation("switch")
        self.wait_for_pause(first)
        self.select("3.0.0")
        second = self.paused_activation("workspace")
        self.assertFalse(select.select([second.stderr], [], [], 0.3)[0])
        self.check_selection("1.0.0")
        first.stdin.close()
        self.assertEqual(first.wait(timeout=5), 0)
        self.wait_for_pause(second)
        self.check_selection("2.0.0")
        second.stdin.close()
        self.assertEqual(second.wait(timeout=5), 0)
        self.check_selection("3.0.0")

    def test_upgrade_rollback_and_remove(self):
        baseline = self.prefix / "contracts.json"
        baseline.write_bytes(b"reviewed")
        other = self.prefix / "gilt-0.8.0"
        other.mkdir()
        (other / "gilt").write_bytes(b"other installation")
        files = [self.keep, baseline, other / "gilt"]
        before = [hashlib.sha256(path.read_bytes()).digest() for path in files]
        self.package()
        self.succeed()
        self.succeed("--activate")
        self.active("1.0.0")
        self.select("2.0.0")
        self.package()
        self.succeed()
        self.active("1.0.0")
        self.succeed("--activate")
        self.active("2.0.0")
        self.assertIn("active version", self.verify("--remove").stderr)
        self.active("2.0.0")
        self.select("1.0.0")
        self.succeed("--activate")
        self.active("1.0.0")
        self.select("2.0.0")
        self.succeed("--remove")
        self.active("1.0.0")
        self.assertFalse(self.destination.exists())
        self.assertEqual(before, [hashlib.sha256(path.read_bytes()).digest() for path in files])

    def test_selected_compiler_separates_opt_in_caches(self):
        for key in ("GILT_NATIVE_CACHE", "GILT_PROOF_CACHE"):
            directory = self.root / key
            directory.mkdir(mode=0o700)
            self.env[key] = str(directory)

        def caches():
            output = subprocess.check_output([self.prefix / "gilt", "caches"],
                                             env=self.env, text=True)
            return [Path(line) for line in output.splitlines()]

        self.package()
        self.succeed()
        self.succeed("--activate")
        first = caches()
        self.assertEqual(len(first), 2)
        for directory in first:
            (directory / "entry").write_bytes(b"old")
        self.select("2.0.0")
        self.package()
        self.succeed()
        self.succeed("--activate")
        for directory in caches():
            self.assertTrue(directory.is_dir())
            self.assertFalse((directory / "entry").exists())
        self.select("1.0.0")
        self.succeed("--activate")
        self.assertEqual(caches(), first)
        for directory in first:
            self.assertEqual((directory / "entry").read_bytes(), b"old")

    def test_candidate_must_pass_the_packaged_sample_before_switching(self):
        self.package()
        self.succeed()
        self.succeed("--activate")
        self.select("2.0.0")
        self.package(compiler=b"""#!/bin/sh
case "$1" in
    --version) echo gilt 2.0.0 ;;
    samples) echo '11 tests passed. Examples only' ;;
esac
""")
        self.succeed()
        self.assertIn("samples failed", self.verify("--activate").stderr)
        self.active("1.0.0")

    def test_preserve_unmanaged_files_and_changed_installation(self):
        self.package()
        self.succeed()
        active = self.prefix / "gilt"
        active.symlink_to(self.keep)
        self.assertIn("unrelated entry", self.verify("--activate").stderr)
        self.assertEqual(active.readlink(), self.keep)
        active.unlink()
        extra = self.destination / "bootstrap" / "review.json"
        extra.write_bytes(b"trusted")
        self.assertIn("unexpected installed entry", self.verify("--remove").stderr)
        self.assertEqual(extra.read_bytes(), b"trusted")
        extra.unlink()
        sample = self.destination / "unions.gilt"
        sample.write_bytes(b"edited")
        for action in ("--activate", "--remove"):
            self.assertIn("installed entry changed", self.verify(action).stderr)
            self.assertEqual(sample.read_bytes(), b"edited")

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


def activation_phase(event, args):
    if event == "ctypes.dlsym" and args[1] == "renameat2":
        return "runner"
    if event == "subprocess.Popen" and Path(args[0]).name == ".gilt-run":
        return args[1][1].removeprefix("--")
    if event == "open" and args[1] == "w" and str(args[0]).endswith("/.gilt-run"):
        return "launcher"
    return {
        "tempfile.mkdtemp": "workspace",
        "shutil.copyfile": "sample",
        "os.symlink": "link",
        "os.rename": "switch",
        "shutil.rmtree": "cleanup",
    }.get(event)


if __name__ == "__main__":
    _, phase, fault, *sys.argv = sys.argv

    def interrupt(event, args):
        if activation_phase(event, args) == phase:
            if fault == "full":
                raise OSError(errno.ENOSPC, os.strerror(errno.ENOSPC))
            if fault == "pause":
                print("paused", file=sys.stderr)
                sys.stdin.read()
                return
            os._exit(75)

    sys.addaudithook(interrupt)
    runpy.run_path(sys.argv[0], run_name="__main__")
