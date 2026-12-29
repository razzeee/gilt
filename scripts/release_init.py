import argparse
import json
from pathlib import Path
import stat
import subprocess
import tempfile

import linux_default
import release_inventory
from release_bytes import run
from release_web import digest, snapshot


SOURCE = """fn matches_byte(x: u8) -> bool
    ensures (result == (x == 7));
{
    (x == 7)
}

test seven {
    matches_byte(7)
}
"""
MANIFEST = dict(edition=1, sources=["src", "tests"], benchmarks=["benches"], verify=dict(
    contracts="contracts.json", proof="required", denyWarnings=True, examples={"src/main.gilt": "expected.gilt"}))
CONTRACT = dict(parameters=[["x", "u8"]], returns="bool", requires=[], ensures=["(result == (x == 7))"])
BASELINE = {"src/main.gilt": dict(schema_version=1, semantics="proof-pure-unsigned-v2",
                                  functions=dict(matches_byte=CONTRACT))}
PROJECT = {
    "src": None, "tests": None, "benches": None,
    "src/main.gilt": SOURCE, "benches/byte.gilt": SOURCE,
    "gilt.json": json.dumps(MANIFEST, sort_keys=True, indent=2),
    "contracts.json": json.dumps(BASELINE, sort_keys=True, indent=2),
    "expected.gilt": """test lower_neighbor {
    !(matches_byte(6))
}

test upper_neighbor {
    !(matches_byte(8))
}

test exact {
    matches_byte(7)
}
""",
}
SENTINEL = {"gilt.json": "preserve me\n"}


def expected(files, path):
    tree = {path: None} if path else {}
    for name, text in files.items():
        tree[str(Path(path) / name)] = None if text is None else digest(text.encode())
    return tree


def matches_stdout(stdout, args, existing):
    if existing:
        result = dict(id="init", phase="command", status="error", detail="gilt.json already exists")
        human = "error  command  init\ngilt.json already exists\ninit: invalid\n"
    else:
        result = dict(id="gilt.json", phase="init", status="passed")
        human = "passed  init  gilt.json\ninit: passed\n"
    summary = dict(schema_version=2, event="summary", command="init", exit=2 if existing else 0,
                   status="invalid" if existing else "passed", rerun=["gilt", *args])
    if "--json" in args:
        actual = linux_default.parse_json(stdout)
        wanted = dict(summary, results=[result])
    elif "--jsonl" in args:
        actual = [linux_default.parse_json(line) for line in stdout.removesuffix("\n").split("\n")]
        wanted = [dict(schema_version=2, event="result", result=result), summary]
    else:
        return stdout == human
    return stdout.endswith("\n") and json.dumps(actual, sort_keys=True) == json.dumps(wanted, sort_keys=True)


def observe(driver, form, path, existing):
    args = form.replace("[PATH]", path).split()
    with tempfile.TemporaryDirectory() as work:
        root = Path(work)
        dest = root / path
        dest.mkdir(exist_ok=True)
        if existing:
            sentinel = dest / "gilt.json"
            sentinel.write_text(SENTINEL["gilt.json"])
            before = sentinel.stat()
        row = run([driver, *args], root, dict(PATH="/usr/bin:/bin", LC_ALL="C", HOME=work, TMPDIR=work))
        row.update(form=form, path=path, existing=existing, tree={}, matches=False)
        try:
            for entry in root.rglob("*"):
                mode = entry.lstat().st_mode
                if not (stat.S_ISDIR(mode) or stat.S_ISREG(mode)):
                    raise ValueError(f"Unexpected file type: {entry}")
                row["tree"][str(entry.relative_to(root))] = None if stat.S_ISDIR(mode) else digest(entry.read_bytes())
            if row["tree"] != expected(SENTINEL if existing else PROJECT, path):
                raise ValueError("Unexpected project tree")
            if existing:
                after = sentinel.stat()
                if (before.st_ino, before.st_ctime_ns) != (after.st_ino, after.st_ctime_ns):
                    raise ValueError("Existing gilt.json was modified or replaced")
            if row["exit"] != (2 if existing else 0) or row["stderr"]:
                raise ValueError("Unexpected exit or stderr")
            if not matches_stdout(row["stdout"], args, existing):
                raise ValueError("Unexpected init output")
            row["matches"] = True
        except (OSError, ValueError, RecursionError) as error:
            row["error"] = str(error)
        return row


def main():
    parser = argparse.ArgumentParser(description="Check init on both relocated drivers. NO SWITCH.")
    for route in linux_default.DRIVERS:
        parser.add_argument("--" + route, type=Path, required=True)
    paths = vars(parser.parse_args())
    before = {route: snapshot(path) for route, path in paths.items()}
    report = dict(schema_version=1, decision="NO SWITCH", matches=False, stages={}, inputs=PROJECT)
    try:
        report.update(release_inventory.trial_source_identity())
        for stage in before.values():
            if "error" in stage:
                raise ValueError(stage["error"])
        if before["c"]["stage_sha256"] == before["direct"]["stage_sha256"]:
            raise ValueError("Expected distinct relocated stages")
        for route, stage in before.items():
            cases = [
                observe(stage["driver"], "init [PATH]" + edition + output, path, existing)
                for edition in ("", " --edition 1") for output in ("", " --json", " --jsonl")
                for path in ("project", "") for existing in (False, True)
            ]
            report["stages"][route] = dict(stage, cases=cases)
        for route, path in paths.items():
            if snapshot(path) != before[route]:
                raise ValueError("Relocated stage changed")
        report["matches"] = all(row["matches"] for stage in report["stages"].values() for row in stage["cases"])
    except (OSError, ValueError, subprocess.SubprocessError) as error:
        report["error"] = str(error)
    print(json.dumps(report, indent=2, sort_keys=True))
    return int(not report["matches"])


if __name__ == "__main__":
    raise SystemExit(main())
