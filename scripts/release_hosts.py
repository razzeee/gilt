import argparse
from datetime import date
import hashlib
import json
import math
import os
from pathlib import Path
import re
import secrets
import shutil
import stat
import subprocess
import sys
import tempfile

from linux_manifest import BOOTSTRAP_FILES, digest
from verify_linux import check_installed

RUN_MODES = ("native", "translated", "emulated")
STEPS = ("install", "offline", "bootstrap")
TRIAL_STEPS = ("previous", "trial", "targets", "sample", "skills", "rebuild", "rollback")
STAGE_INPUTS = set(BOOTSTRAP_FILES) - {"gilt", "native_strings.c", "native_strings.h"}
STAGE_TOOLS = set("""
    gilt-driver compiler project scan rules tables baseline rebuild pure named elf lower samples
    response report projects imperative preview editor modular driver
""".split())


def read_evidence(parser, path, expected_digest=None):
    def unique_fields(pairs):
        record = {}
        for key, value in pairs:
            if key in record:
                parser.error(f"evidence: duplicate JSON field {key!r}")
            record[key] = value
        return record

    def invalid_number(value):
        parser.error(f"evidence: invalid JSON number {value}")

    def finite_float(value):
        number = float(value)
        if not math.isfinite(number):
            invalid_number(value)
        return number

    try:
        raw = path.read_bytes()
        if expected_digest is not None and hashlib.sha256(raw).hexdigest() != expected_digest:
            parser.error("stage receipt SHA-256 mismatch")
        return json.loads(raw, object_pairs_hook=unique_fields,
                          parse_constant=invalid_number, parse_float=finite_float)
    except ValueError as error:
        parser.error(f"evidence: {error}")


def validate_result(parser, index, run, trial):
    def reject(field, reason):
        parser.error(f"evidence[{index}].{field}: {reason}")

    if not isinstance(run, dict):
        parser.error(f"evidence[{index}]: expected a host result")
    steps = TRIAL_STEPS if trial else STEPS
    if trial:
        if run.get("kind") != "trial" or any(step in run for step in STEPS):
            reject("kind", "expected separate trial evidence")
    elif run.get("kind") == "trial":
        reject("kind", "expected production evidence")
    host = run.get("host")
    if not isinstance(host, str) or not re.fullmatch(r"[a-zA-Z0-9_]+(?:-[a-zA-Z0-9_.]+){2,}", host):
        reject("host", "expected a host triple")
    mode = run.get("mode")
    if mode not in (*RUN_MODES, "cross-built", "unavailable"):
        reject("mode", "expected native, translated, emulated, cross-built or unavailable")
    try:
        if date.fromisoformat(run.get("date")).isoformat() != run["date"]:
            reject("date", "expected YYYY-MM-DD")
    except (TypeError, ValueError):
        reject("date", "expected YYYY-MM-DD")
    for field, length in (("revision", 40), ("archive_sha256", 64), ("manifest_sha256", 64)):
        if mode in RUN_MODES or field in run:
            value = run.get(field)
            if not isinstance(value, str) or not re.fullmatch(f"[0-9a-f]{{{length}}}", value):
                reject(field, f"expected {length} lowercase hexadecimal digits")
    if mode not in RUN_MODES:
        for field in (*steps, "clean"):
            if field in run:
                reject(field, f"{mode} has no execution results")
        return
    if not isinstance(run.get("clean"), bool):
        reject("clean", "expected a boolean")
    allowed = ("passed", "failed")
    for step in steps:
        if run.get(step) not in allowed:
            reject(step, "expected " + " or ".join(allowed))
        if run[step] == "failed":
            allowed = ("skipped",)


def qualifies(candidate, run):
    steps = TRIAL_STEPS if candidate.get("kind") == "trial" else STEPS
    return (
        candidate["host"] == "x86_64-unknown-linux-gnu"
        and all(run.get(key) == value for key, value in candidate.items())
        and run.get("mode") == "native"
        and run.get("clean") is True
        and all(run.get(step) == "passed" for step in steps)
    )


def stage_files(stage):
    files = {}
    if stage.lstat().st_mode != stat.S_IFDIR | 0o700:
        raise ValueError(f"{stage}: expected a private stage directory")
    names = set(os.listdir(stage))
    expected = STAGE_INPUTS | STAGE_TOOLS
    if names != expected:
        raise ValueError(f"{stage}: missing {sorted(expected - names)}, extra {sorted(names - expected)}")
    for path in stage.iterdir():
        info = path.lstat()
        tool = path.name in STAGE_TOOLS
        mode = 0o700 if tool else 0o600
        if info.st_mode != stat.S_IFREG | mode or info.st_nlink != 1:
            raise ValueError(f"{path}: expected a regular file with mode {mode:o} and no links")
        if tool:
            with path.open("rb") as binary:
                if binary.read(6) != b"\x7fELF\x02\x01":
                    raise ValueError(f"{path}: expected a 64-bit Linux executable")
        files[path.name] = digest(path)
    return files


def check_stage_inputs(stage, bootstrap, entries):
    def verified(name):
        data = (bootstrap / name).read_bytes()
        if hashlib.sha256(data).hexdigest() != entries[f"bootstrap/{name}"]["sha256"]:
            raise ValueError(f"{name}: bootstrap input differs from signed manifest")
        return data

    io = (verified("native_io.c")
          + b"#include <setjmp.h>\n"
            b"static _Thread_local jmp_buf failure;\n"
            b"static _Noreturn void trap(void) { longjmp(failure, 1); }\n"
          + verified("native_strings.h") + verified("native_strings.c"))
    expected = {name: entries[f"bootstrap/{name}"]["sha256"] for name in STAGE_INPUTS}
    expected["native_io.c"] = hashlib.sha256(io).hexdigest()
    original = stage_files(stage)
    for filename, checksum in expected.items():
        if original[filename] != checksum:
            raise ValueError(f"{filename}: stage input differs from signed manifest")
    return original


def check_source_edit(stage, original, cwd, env, expected_digest):
    from trial_stages import installation_digest

    rebuilt_digest = installation_digest(stage)
    source = stage / "driver.gilt"
    text = source.read_bytes()
    line = b"gilt samples SOURCE"
    statement = b'print("' + line + b'");'
    if text.count(statement) != 1:
        raise ValueError("expected one samples help line in driver.gilt")
    driver = stage / "gilt-driver"
    before = subprocess.check_output([driver, "--help"], cwd=cwd, env=env)
    if before.splitlines().count(line) != 1:
        raise ValueError("unexpected samples help before rebuild")
    replacement = b"gilt samples " + secrets.token_hex(12).encode()
    source.write_bytes(text.replace(statement, statement.replace(line, replacement)))
    edited = original | {source.name: digest(source)}
    changed = cwd / "changed"
    subprocess.run([driver, "rebuild", changed, "--backend", "c"],
                   cwd=cwd, env=env, stdout=sys.stderr, check=True)
    files = stage_files(changed)
    if (stage_files(stage) != edited or files["driver"] == original["driver"]
            or files != dict(edited, driver=files["driver"])):
        raise ValueError("expected the source edit to rebuild only the driver tool")
    shutil.rmtree(stage)
    (changed / source.name).write_bytes(text)
    after = subprocess.check_output([changed / driver.name, "--help"], cwd=cwd, env=env)
    if after != before.replace(line, replacement):
        raise ValueError("rebuilt driver did not apply the samples help edit")
    for inventory in (original, files):
        if len({inventory[name] for name in STAGE_TOOLS}) != len(STAGE_TOOLS):
            raise ValueError("duplicate stage tools in rebuild")
    if rebuilt_digest != expected_digest:
        raise ValueError("rebuild differs from trusted C stage")


def check_trial(run, archive, verify, work, prefix, env, guidance):
    def invoke(*command):
        return subprocess.check_output(command, cwd=work, env=env)

    def sample(driver, source, cwd, environment):
        def execute(*command, data=None):
            return subprocess.check_output(command, cwd=cwd, env=environment, input=data)

        if execute(driver, "samples", source).strip() != b"examples passed: 1":
            raise ValueError(f"{driver}: expected one passing example")
        probe = cwd / "high.gilt"
        baseline = cwd / "high.baseline.gilt"
        contract = b"fn high(x:u64)->bool ensures result==(x>4294967296); {x>4294967296}\n"
        probe.write_bytes(contract)
        baseline.write_bytes(contract)
        output = cwd / "output"
        build = [driver, "build", probe, "--baseline", baseline, "--backend", "direct", "--out"]
        execute(*build, output)
        if probe.read_bytes() != contract or baseline.read_bytes() != contract:
            raise ValueError(f"{driver}: changed build inputs")
        program = output / "program"
        if output.is_symlink() or not stat.S_ISREG(program.lstat().st_mode):
            raise ValueError(f"{program}: expected a regular executable")
        inputs = b"0 4294967296\n0 4294967297\n0 0\n0 18446744073709551615\n"
        if execute(program, data=inputs) != b"0\n1\n0\n1\n":
            raise ValueError(f"{driver}: incorrect program output for u64 boundary cases")
        shutil.rmtree(output)
        probe.write_bytes(contract.replace(b"{x>4294967296}", b"{x>4294967295}"))
        failed = subprocess.run([*build, output], cwd=cwd, env=environment, capture_output=True)
        diagnostic = (b"gilt: " + os.fsencode(probe)
                      + b": counterexample: high at bytes 29..51: result==(x>4294967296)")
        if (failed.returncode != 1 or failed.stderr.splitlines()[-2:] != [diagnostic, b"x=4294967296"]
                or os.path.lexists(output) or baseline.read_bytes() != contract):
            raise ValueError(f"{driver}: expected a counterexample at 4294967296: {failed.stderr!r}")

    install = [*verify, "--prefix", prefix]
    name = archive.name.removesuffix(".tar.gz")
    previous = prefix / name
    active = prefix / "gilt"
    trial = prefix / ("trial-" + name)
    stage = trial / "stage"
    driver = stage / "gilt-driver"
    source = trial / "unions.gilt"
    project = prefix / "project"
    manifest = Path(f"{archive}.json")
    metadata = json.loads(manifest.read_bytes())

    def snapshot():
        paths = [archive, manifest, Path(f"{manifest}.sig"), previous, project, active,
                 *previous.rglob("*"), *project.rglob("*")]
        state = {}
        for path in paths:
            info = path.lstat()
            content = None
            if stat.S_ISLNK(info.st_mode):
                content = path.readlink()
            elif stat.S_ISREG(info.st_mode):
                content = digest(path)
            state[path] = (info.st_ino, info.st_mode, info.st_ctime_ns, content)
        return state

    step = "previous"
    try:
        expected = guidance.read_bytes()
        if not expected:
            raise ValueError("empty skills guidance")
        invoke(*install)
        invoke(*install, "--activate")
        if active.readlink() != Path(name) / ".gilt-run":
            raise ValueError("unexpected active launcher")
        project.mkdir()
        example = project / "unions.gilt"
        shutil.copyfile(previous / example.name, example)
        (project / "contracts.json").write_bytes(b"{}\n")
        before = snapshot()
        run[step] = "passed"

        step = "trial"
        output = invoke(*install, "--trial")
        if not output.endswith(os.fsencode(driver) + b"\n") or snapshot() != before:
            raise ValueError("unexpected published driver or changed installation")
        original = check_stage_inputs(stage, previous / "bootstrap", metadata["entries"])
        run[step] = "passed"

        step = "targets"
        targets = invoke(driver, "build", "--list-targets").splitlines()
        for line in (b"verification available z3", b"native exe c available gcc",
                      b"native exe direct available x86_64-linux"):
            if line not in targets:
                raise ValueError(f"missing trial target: {line.decode()}")
        answers = subprocess.check_output(["z3", "-in"], cwd=work, env=env,
                                          input=b"(check-sat)\n(assert false)\n(check-sat)\n")
        if answers.splitlines() != [b"sat", b"unsat"]:
            raise ValueError("unexpected Z3 answers")
        run[step] = "passed"

        step = "sample"
        sample(driver, source, work, env)
        run[step] = "passed"

        step = "skills"
        if invoke(trial / "gilt", "skills") != expected:
            raise ValueError("bundled skills differ from reviewed guidance")
        run[step] = "passed"

        step = "rebuild"
        with (tempfile.TemporaryDirectory(dir=work.parent) as temp,
              tempfile.TemporaryDirectory(dir=work.parent) as storage):
            cwd = Path(temp)
            relocated = stage.rename(cwd / "relocated")
            rebuilt = cwd / "rebuilt"
            example_copy = cwd / source.name
            shutil.copyfile(example, example_copy)
            tools = cwd / "bin"
            tools.mkdir()
            for name in ("z3", "as", "gcc", "ld", "sed"):
                executable = shutil.which(name, path=env["PATH"])
                if not executable:
                    raise ValueError(f"missing rebuild tool: {name}")
                (tools / name).symlink_to(Path(executable).absolute())
            isolated = dict(PATH=str(tools), TMPDIR=str(cwd))
            saved = work.rename(Path(storage) / "installation")
            try:
                Path(storage).chmod(0)
                subprocess.run([relocated / driver.name, "rebuild", rebuilt, "--backend", "c"],
                               cwd=cwd, env=isolated, stdout=sys.stderr, check=True)
                if stage_files(rebuilt) != original or stage_files(relocated) != original:
                    raise ValueError("relocated rebuild changed stage files or permissions")
                shutil.rmtree(relocated)
                build_tools = {tool: tool.readlink() for tool in tools.iterdir() if tool.name != "z3"}
                for tool in build_tools:
                    tool.unlink()
                sample(rebuilt / driver.name, example_copy, cwd, isolated)
                if stage_files(rebuilt) != original:
                    raise ValueError("rebuilt stage changed during execution")
                for tool, target in build_tools.items():
                    tool.symlink_to(target)
                check_source_edit(rebuilt, original, cwd, isolated, run["installation_sha256"])
            finally:
                Path(storage).chmod(0o700)
                saved.rename(work)
        run[step] = "passed"

        step = "rollback"
        check_installed(trial, metadata["entries"], runner=None, script=None)
        shutil.rmtree(trial)
        if snapshot() != before:
            raise ValueError("trial changed the active installation, project or inputs")
        if (invoke(active, "--version").strip() != f"gilt {metadata['version']}".encode()
                or not re.search(rb"\b1 tests passed\b", invoke(active, "samples", example))
                or snapshot() != before):
            raise ValueError("previous compiler failed rollback check")
        run[step] = "passed"
    except (OSError, ValueError, subprocess.CalledProcessError) as error:
        run[step] = "failed"
        print(f"trial {step}: {error}", file=sys.stderr)


def record(args, candidate, archive, verify, work):
    run = dict(candidate, date=date.today().isoformat(), mode=args.run, clean=args.clean,
               **dict.fromkeys(TRIAL_STEPS if args.trial else STEPS, "skipped"))
    prefix = work / "prefix"
    prefix.mkdir(mode=0o700)
    scripts = Path(__file__).resolve().parent
    installed = prefix / archive.name.removesuffix(".tar.gz")
    env = dict(PATH=os.environ["PATH"], HOME=str(work), TMPDIR=str(work), LC_ALL="C")
    if args.trial:
        check_trial(run, archive, verify, work, prefix, env,
                    args.skills or scripts.parent / "skills/gilt/SKILL.md")
    else:
        for step, command in (
            ("install", [*verify, "--prefix", prefix]),
            ("offline", [sys.executable, scripts / "check_linux_offline.py", installed]),
            ("bootstrap", ["bash", scripts / "check-linux-archive.sh", "--bootstrap-only", archive]),
        ):
            result = subprocess.run(command, cwd=work, env=env, stdout=sys.stderr)
            if result.returncode:
                run[step] = "failed"
                break
            run[step] = "passed"
    print(json.dumps([run], indent=2, allow_nan=False))
    return 0 if qualifies(candidate, run) else 1


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("archive", type=Path)
    parser.add_argument("--allowed-signers", required=True, type=Path)
    parser.add_argument("--revision", required=True)
    parser.add_argument("--host", required=True)
    source = parser.add_mutually_exclusive_group(required=True)
    source.add_argument("evidence", type=Path, nargs="?")
    source.add_argument("--run", choices=RUN_MODES)
    parser.add_argument("--clean", action="store_true", help="confirm a clean offline host")
    parser.add_argument("--trial", action="store_true", help="qualify the standalone trial")
    parser.add_argument("--skills", type=Path, help="reviewed SKILL.md for a trial run")
    parser.add_argument("--receipt", type=Path, help="trusted trial build's stages.json")
    parser.add_argument("--receipt-sha256", help="independently obtained stage receipt digest")
    args = parser.parse_args()
    if args.trial and not (args.receipt and args.receipt_sha256):
        parser.error("--trial requires --receipt and --receipt-sha256")
    if not args.trial and (args.receipt or args.receipt_sha256):
        parser.error("stage receipts require --trial")
    if args.skills and not (args.trial and args.run):
        parser.error("--skills requires --trial and --run")
    if args.clean and not args.run:
        parser.error("--clean requires --run")
    if not re.fullmatch("[0-9a-f]{40}", args.revision):
        parser.error("expected a full source revision")
    with tempfile.TemporaryDirectory() as temp:
        work = Path(temp).resolve()
        archive = work / args.archive.name
        for suffix in ("", ".json", ".json.sig"):
            shutil.copyfile(f"{args.archive}{suffix}", f"{archive}{suffix}")
        verify = [
            sys.executable, Path(__file__).resolve().with_name("verify_linux.py"), archive,
            "--allowed-signers", args.allowed_signers.resolve(), "--revision", args.revision,
            "--host", args.host,
        ]
        subprocess.run(verify, check=True, stdout=sys.stderr)
        candidate = dict(host=args.host, revision=args.revision, archive_sha256=digest(archive),
                         manifest_sha256=digest(Path(f"{archive}.json")))
        if args.trial:
            receipt = read_evidence(parser, args.receipt, args.receipt_sha256)
            if not isinstance(receipt, dict) or any(receipt.get(k) != v for k, v in candidate.items()):
                parser.error("stage receipt differs from signed candidate")
            stages = receipt.get("stages")
            route = stages.get("c") if isinstance(stages, dict) else None
            if not isinstance(route, dict) or route.get("backend") != "c":
                parser.error("expected a C stage in the receipt")
            installation = route.get("installation_sha256")
            if not isinstance(installation, str) or not re.fullmatch("[0-9a-f]{64}", installation):
                parser.error("invalid C stage installation digest")
            candidate["installation_sha256"] = installation
            candidate["kind"] = "trial"
        if args.run:
            return record(args, candidate, archive, verify, work)
    records = read_evidence(parser, args.evidence)
    if not isinstance(records, list):
        parser.error("expected a list of dated host results")
    for index, run in enumerate(records):
        validate_result(parser, index, run, args.trial)
    hosts = [args.host] if any(qualifies(candidate, run) for run in records) else []
    print(json.dumps(dict(candidate=candidate, evidence=records, qualified_hosts=hosts),
                     indent=2, allow_nan=False))
    return 0 if hosts else 1


if __name__ == "__main__":
    try:
        sys.exit(main())
    except (OSError, ValueError, subprocess.CalledProcessError) as error:
        raise SystemExit(f"gilt: {error}")
