import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import stat
import subprocess
import tempfile

import installed_builds as builds
import linux_default
import release_inventory
from release_bytes import CALLER, run


SOURCE = "release_integers.gilt"
TYPES = "u8 i8 u16 i16 u32 i32 u64 i64".split()
SUBSET = ["u8", "u16", "u64"]
FORMS = {"build FILE --target TARGET": [], "web module javascript": ["--emit", "module"]}
SUMMARY = builds.human(dict(builds.shared(pinned=False))["web module javascript"])


def inputs(types, source):
    functions = {"id_" + t: dict(parameters=[["x", t]], returns=t, requires=[], ensures=["(result == x)"])
                 for t in types}
    baseline = dict(schema_version=1, semantics="proof-pure-unsigned-v2", functions=functions)
    return {SOURCE: source, "trusted.json": json.dumps(baseline)}


def digest(data):
    return hashlib.sha256(data).hexdigest()


def expected(files, stage, module):
    idle = dict(execution="not-run", translation_validation="not-run", certificate_replay="not-run")
    artifact = dict(idle, target="web", backend="javascript", path="program.mjs", startup="passed",
                    sha256=module, abi="gilt-js-v2", emit="module")
    return dict(idle, source_proof={"status": "passed"}, executables_validated=False,
                source_sha256=digest(files[SOURCE].encode()), baseline_sha256=digest(files["trusted.json"].encode()),
                compiler_sha256=stage, artifacts=[artifact])


def outputs(out):
    if out.is_symlink() or not out.is_dir():
        raise ValueError("Missing build directory")
    files = {}
    manifest = None
    errors = []
    for path in out.iterdir():
        try:
            if not stat.S_ISREG(path.lstat().st_mode):
                raise ValueError(f"Expected regular output: {path.name}")
            data = path.read_bytes()
        except (OSError, ValueError) as error:
            errors.append(str(error))
            continue
        files[path.name] = digest(data)
        if path.name == "build.json":
            manifest = data
    return files, manifest, errors


def snapshot(path):
    result = dict(path=str(path))
    try:
        driver = path.resolve(strict=True)
        result["driver"] = str(driver)
        if driver.name != "gilt-driver" or os.path.lexists(driver.parent / "gilt"):
            raise ValueError("Expected a relocated gilt-driver without a sibling gilt")
        result["stage_sha256"] = builds.stage_digest(driver.parent)
    except (OSError, ValueError, RuntimeError) as error:
        result["error"] = str(error)
    return result


def unchanged(root, files):
    return all(not (root / k).is_symlink() and (root / k).is_file()
               and (root / k).read_bytes() == v.encode() for k, v in files.items())


def observe(stage, flags, report, node, diagnostic=False):
    reason = stage.get("error") or report.get("error")
    if not reason and snapshot(Path(stage["path"])) != stage:
        reason = "Relocated stage changed"
    if reason:
        return dict(matches=False, build={"skipped": reason}, caller={"skipped": reason})
    row = dict(matches=False, build={"skipped": "Setup failed"}, caller={"skipped": "Build failed"})
    files = report["diagnostic_inputs" if diagnostic else "inputs"]
    try:
        with tempfile.TemporaryDirectory() as work:
            root = Path(work)
            out = root / "app"
            path = os.environ.get("PATH", os.defpath)
            env = dict(PATH=str(node.parent) + os.pathsep + path if node else path, HOME=work, TMPDIR=work, LC_ALL="C")
            for name in ("GILT_Z3", "LD_LIBRARY_PATH"):
                if name in os.environ:
                    env[name] = os.environ[name]
            if "GILT_Z3" not in env and shutil.which("z3"):
                env["GILT_Z3"] = shutil.which("z3")
            for name, text in files.items():
                (root / name).write_bytes(text.encode())
            argv = [stage["driver"], "build", SOURCE, "--baseline", "trusted.json", "--target", "web",
                    *flags, "--out", "app"]
            build = row["build"] = run(argv, root, env)
            row["inputs_unchanged"] = unchanged(root, files)
            row["digests"], raw, errors = outputs(out) if os.path.lexists(out) else ({}, None, [])
            if raw is not None:
                row["manifest_raw"] = raw.decode(errors="surrogateescape")
                parsed = linux_default.parse_json(raw)
                canonical = json.dumps(parsed, sort_keys=True, allow_nan=False)
                row["manifest"] = parsed
            if errors:
                raise ValueError("; ".join(errors))
            if build["exit"] != 0 or build["stderr"] or build["stdout"] != SUMMARY:
                raise ValueError("Unexpected web build result")
            if row["digests"].keys() != {"program.mjs", "build.json"}:
                raise ValueError("Unexpected web outputs")
            manifest = expected(files, stage["stage_sha256"], row["digests"]["program.mjs"])
            if canonical != json.dumps(manifest, sort_keys=True):
                raise ValueError("Unexpected web manifest")
            if not row["inputs_unchanged"]:
                raise ValueError("Web inputs changed")
            if snapshot(Path(stage["path"])) != stage:
                raise ValueError("Relocated stage changed")
            if not node:
                raise ValueError("Node unavailable")
            if digest(CALLER.read_bytes()) != report["caller_sha256"]:
                raise ValueError("Caller changed")
            mode = ["--subset"] if diagnostic else []
            result = row["caller"] = run([str(node), str(CALLER), *mode, "program.mjs", "--report"], out, env)
            row["after"], _, errors = outputs(out)
            row["inputs_unchanged"] = unchanged(root, files)
            if errors:
                raise ValueError("; ".join(errors))
            names = " ".join("id_" + t for t in (SUBSET if diagnostic else TYPES))
            if result["exit"] != 0 or result["stderr"] or result["stdout"] != names + "\n":
                raise ValueError("Unexpected Node caller result")
            if row["after"] != row["digests"]:
                raise ValueError("Web outputs changed")
            if not row["inputs_unchanged"]:
                raise ValueError("Web inputs changed")
            if snapshot(Path(stage["path"])) != stage or digest(CALLER.read_bytes()) != report["caller_sha256"]:
                raise ValueError("Stage or caller changed")
            row["matches"] = True
    except (OSError, ValueError, RecursionError) as error:
        row["error"] = str(error)
        if "skipped" in row["caller"]:
            row["caller"]["skipped"] = str(error)
    return row


def main():
    parser = argparse.ArgumentParser(description="Compare release web integer callers. NO SWITCH.")
    for route in linux_default.DRIVERS:
        parser.add_argument("--" + route, type=Path, required=True)
    args = parser.parse_args()
    paths = {route: getattr(args, route) for route in linux_default.DRIVERS}
    before = {route: snapshot(path) for route, path in paths.items()}
    report = dict(schema_version=1, decision="NO SWITCH", matches=False, stages={})
    probe = report["node"] = run(["node", "-p", "process.execPath"], Path.cwd(), os.environ)
    try:
        node = Path(probe["stdout"].strip())
        if (probe["exit"] != 0 or probe["stderr"] or not node.is_absolute()
                or not node.is_file() or not os.access(node, os.X_OK)):
            node = None
    except (OSError, ValueError):
        node = None
    try:
        report["inputs"] = inputs(TYPES, CALLER.with_suffix(".gilt").read_bytes().decode())
        report["diagnostic_inputs"] = inputs(SUBSET, "".join(
            f"fn id_{t}(x: {t}) -> {t} ensures result == x; {{ x }}\n" for t in SUBSET))
        report["caller_sha256"] = digest(CALLER.read_bytes())
        report.update(release_inventory.trial_source_identity())
        for field in ("driver", "stage_sha256"):
            if field in before["c"] and before["c"][field] == before["direct"].get(field):
                raise ValueError("Expected distinct relocated drivers and stage digests")
    except (OSError, ValueError, subprocess.SubprocessError) as error:
        report["error"] = str(error)
    for route, stage in before.items():
        cases = {name: observe(stage, flags, report, node) for name, flags in FORMS.items()}
        diagnostic = observe(stage, ["--emit", "module"], report, node, diagnostic=True)
        report["stages"][route] = dict(stage, cases=cases, diagnostic=diagnostic)
    after = {route: snapshot(path) for route, path in paths.items()}
    for route, stage in report["stages"].items():
        stage["after"] = after[route]
    try:
        if before != after:
            raise ValueError("Relocated stage changed")
        if "error" not in report and (digest(CALLER.read_bytes()) != report["caller_sha256"]
                                      or CALLER.with_suffix(".gilt").read_bytes() != report["inputs"][SOURCE].encode()
                                      or release_inventory.trial_source_identity()["revision"] != report["revision"]):
            raise ValueError("Checkout, source or caller changed")
        report["matches"] = all(row["matches"] for stage in report["stages"].values()
                                for row in stage["cases"].values())
    except (OSError, ValueError, subprocess.SubprocessError) as error:
        report["error"] = str(error)
    print(json.dumps(report, indent=2, sort_keys=True))
    return int(not report["matches"])


if __name__ == "__main__":
    raise SystemExit(main())
