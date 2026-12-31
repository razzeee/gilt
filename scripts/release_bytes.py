import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile

import installed_builds as builds
import linux_default
import release_inventory


CALLER = Path(__file__).resolve().with_name("release_integers.mjs")
CASE = dict(builds.shared(pinned=False))["build FILE --target TARGET ..."]


def run(argv, cwd, env, data=""):
    record = dict(argv=argv, stdin=data)
    try:
        result = subprocess.run(argv, cwd=cwd, env=env, input=data.encode(), capture_output=True, timeout=60)
        record["exit"] = result.returncode
    except (OSError, subprocess.TimeoutExpired) as error:
        record.update(exit=None, error=str(error))
        result = error
    for stream in ("stdout", "stderr"):
        raw = getattr(result, stream, None) or b""
        record[stream] = raw.decode(errors="surrogateescape")
    return record


def outputs(out):
    if out.is_symlink() or not out.is_dir():
        raise ValueError("Missing build directory")
    digests = {}
    for path in out.iterdir():
        if path.is_symlink() or not path.is_file():
            raise ValueError(f"Expected regular output: {path.name}")
        digests[path.name] = hashlib.sha256(path.read_bytes()).hexdigest()
    if digests.keys() != {"program", "program.c", "program.mjs", "build.json"}:
        raise ValueError(f"Unexpected output set: {sorted(digests)}")
    return digests


def observe(driver, node):
    row = dict(driver=str(driver), matches=False)
    try:
        driver = driver.resolve(strict=True)
        stage = driver.parent
        if driver.name != "gilt-driver" or os.path.lexists(stage / "gilt"):
            raise ValueError("Expected a relocated gilt-driver without a sibling gilt")
        row.update(driver=str(driver), stage_sha256=builds.stage_digest(stage))
        with tempfile.TemporaryDirectory() as work:
            root = Path(work)
            out = root / "app"
            env = dict(PATH=str(node.parent) + os.pathsep + os.environ["PATH"], HOME=work, TMPDIR=work, LC_ALL="C")
            for name in ("CC", "GILT_Z3", "LD_LIBRARY_PATH"):
                if name in os.environ:
                    env[name] = os.environ[name]
            if "GILT_Z3" not in env and shutil.which("z3"):
                env["GILT_Z3"] = shutil.which("z3")
            for name, text in CASE.files.items():
                (root / name).write_bytes(text.encode())
            row["build"] = run([str(driver), *CASE.command.split()], root, env)
            if row["build"]["exit"] != 0:
                raise ValueError("Combined native and web build failed")
            row["digests"] = outputs(out)
            row["manifest"] = linux_default.parse_json((out / "build.json").read_bytes())
            row["native"] = run(["./program"], out, env, "".join(f"0 {n}\n" for n in range(256)))
            row["web"] = run([str(node), str(CALLER), "--byte", "program.mjs"], out, env)
            for target in CASE.targets:
                if row[target]["exit"] != 0 or row[target]["stderr"] or row[target]["stdout"] != builds.OUTPUT:
                    raise ValueError(f"Unexpected {target} byte caller result")
            if outputs(out) != row["digests"] or builds.stage_digest(stage) != row["stage_sha256"]:
                raise ValueError("Stage or build outputs changed")
            evidence = dict(row["build"], stage_sha256=row["stage_sha256"], manifest=row["manifest"],
                            digests={k: v for k, v in row["digests"].items() if k != "build.json"},
                            unchanged=all((root / k).read_bytes() == v.encode() for k, v in CASE.files.items()),
                            results={target: row[target]["stdout"] for target in CASE.targets})
            if not builds.matches(evidence, CASE):
                raise ValueError("Combined build or manifest differs from the trusted inputs and stage")
            row["matches"] = True
    except (OSError, ValueError) as error:
        row["error"] = str(error)
    return row


def main():
    parser = argparse.ArgumentParser(description="Check release byte callers on both relocated drivers. NO SWITCH.")
    for route in linux_default.DRIVERS:
        parser.add_argument("--" + route, type=Path, required=True)
    args = parser.parse_args()
    report = dict(schema_version=1, decision="NO SWITCH", matches=False, **release_inventory.trial_source_identity(),
                  inputs=CASE.files, caller_sha256=hashlib.sha256(CALLER.read_bytes()).hexdigest())
    try:
        node = Path(subprocess.check_output(["node", "-p", "process.execPath"], text=True, timeout=5).strip())
    except (OSError, subprocess.SubprocessError) as error:
        print(json.dumps(dict(report, error=str(error))))
        return 1
    stages = {route: observe(getattr(args, route), node) for route in linux_default.DRIVERS}
    report["stages"] = stages
    if all(row["matches"] for row in stages.values()):
        if stages["c"]["stage_sha256"] == stages["direct"]["stage_sha256"]:
            report["error"] = "Expected two distinct relocated stages"
        else:
            report["matches"] = True
    print(json.dumps(report, indent=2, sort_keys=True))
    return int(not report["matches"])


if __name__ == "__main__":
    raise SystemExit(main())
