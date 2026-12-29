import argparse
import json
from pathlib import Path
import re

import check_support
import compare_installed
import installed_coverage


ROOT = Path(__file__).resolve().parents[1]
INVENTORY = ROOT / "bootstrap/capabilities.json"
GUIDE = ROOT / "docs/trial-capabilities.md"
HEADING = "## Operations"


def exact(label, actual, expected):
    difference = set(actual) ^ set(expected)
    if difference or len(actual) != len(expected):
        raise ValueError(f"{label}: different or duplicate entries: {sorted(difference)}")


def check_operations(data):
    operations = data["operations"]
    driver = (ROOT / "bootstrap/driver.gilt").read_text()
    usage = re.findall(r'print\("gilt ([^"]+)"\);', driver)
    requests = {"--help", "check FILE", "test FILE"}
    for line in usage:
        removed = 1
        while removed:
            line, removed = re.subn(r" \[--[^\[\]]*\]", "", line)
        requests.add(line.removesuffix(" [OPTIONS]"))
    exact("driver requests", operations, requests)
    for name, row in operations.items():
        if not row["proof"] or not row["limits"] or not isinstance(row["requires"], list):
            raise ValueError(f"{name}: missing proof scope, limits or dependencies")
        needs_solver = name.startswith(("bootstrap ", "rebuild ", "prove ", "baseline ", "verify ",
                                        "build --source ", "build SOURCE ", "runtime SOURCE --verify"))
        if needs_solver != ("Z3" in row["requires"]):
            raise ValueError(f"{name}: incorrect Z3 requirement")
        formats = ["human"]
        if name in ("init [PATH]", "check [PATH]", "test [PATH]", "verify [PATH]"):
            formats += ["json", "jsonl"]
        elif name.startswith(("check ", "test ", "prove ", "obligation ", "build SOURCE", "build --source")):
            formats += ["json"]
        elif name.startswith(("preview ", "runtime SOURCE --verify")):
            formats = ["json"]
        elif name == "lsp":
            formats = ["json-rpc"]
        elif name.startswith("workspace "):
            formats = ["jsonl"]
        exact(f"{name} formats", row["formats"], formats)
    for command, (file_case, _) in compare_installed.REVIEWED.items():
        scope = "check [PATH]" if "--edition" in file_case else file_case.removesuffix(" --json")
        report = compare_installed.CHECKS[command][1]
        if report.get("evidence_kind") == "exhaustive-verification":
            expected = "exhaustive and examples" if report["tests_passed"] else "exhaustive"
        else:
            expected = report["results"][0]["phase"] + " only"
        if operations[scope]["proof"] != expected:
            raise ValueError(f"{scope}: expected {expected}")


def check(data):
    if data["schema_version"] != 1:
        raise ValueError("unknown capability schema")
    commands = {entry.split()[0] for entry in compare_installed.COMMANDS | compare_installed.PROJECT
                if entry != "(no arguments)"}
    commands.update(entry.split()[0] for entry in compare_installed.STANDALONE
                    if entry.startswith(("bootstrap ", "rebuild ")))
    supported = {entry.split()[0] for entry in data["operations"]}
    exact("installed commands", [*supported, *data["unsupported"]["unsupported-command"]], commands)
    versioned = [request for request in data["unsupported"]["unsupported-option"]
                 if request.startswith("--cli-version ")]
    exact("versioned requests", versioned,
          {f"--cli-version 2 {name}" for name in compare_installed.VERSIONED})
    required = {flag for flags in compare_installed.REQUIRED for flag in flags.split()
                if flag in installed_coverage.OPTIONS}
    checks = data["build_checks"]
    exact("required build checks", [flag for name, row in checks.items()
                                    for flag in (name.split()[0], row["timeout"])], required)
    check_operations(data)
    exact("build routes", data["routes"], check_support.INSTALLED)
    options = data["build_options"]
    targets = {route.split()[0] for route in check_support.INSTALLED}
    exact("targets", options["--target"], targets | {"all"})
    exact("emits", options["--emit"], {route.split()[1] for route in check_support.INSTALLED})
    exact("backends", options["--backend"],
          {route.split()[2] for route in check_support.INSTALLED if route.startswith("native ")})
    exact("target groups", data["groups"], check_support.INSTALLED_ALL)
    for group, routes in check_support.INSTALLED_ALL.items():
        exact(group, data["groups"][group], routes)
    for route in check_support.UNSUPPORTED:
        if route not in data["unsupported"]["unsupported-emit"]:
            raise ValueError(f"missing unsupported emit: {route}")
    for request, code, exit_status in (
        ("prove inline timeout or unknown", "proof-inconclusive", 2),
        ("prove modular timeout or unknown", "incomplete", 2),
        ("replay timeout", "proof-incomplete", 1),
        ("translation timeout", "proof-incomplete", 2),
        ("prove missing Z3", "missing-dependency", 2),
        ("verify missing Z3", "missing-dependency", 3),
    ):
        if data["outcomes"][request] != {"status": "incomplete", "exit": exit_status, "code": code}:
            raise ValueError(f"{request}: expected incomplete with {code} and exit {exit_status}")


def table(headers, rows):
    yield "| " + " | ".join(headers) + " |"
    yield "|" + " --- |" * len(headers)
    for row in rows:
        yield "| " + " | ".join(row) + " |"
    yield ""


def tables(data):
    yield HEADING
    yield ""
    yield data["host"]
    yield ""
    domain = data["exhaustive"]
    yield (f"Exhaustive checks cover {', '.join(domain['types'])} with at most "
           f"{domain['inputs_before_preconditions']:,} combinations per function before preconditions.")
    yield ""
    for name, detail in data["budgets"].items():
        yield f"- `{name}`: {detail}"
    yield ""
    yield from table(["Request", "Formats", "Tools and inputs", "Scope", "Limits"], (
        (f"`{name}`", ", ".join(row["formats"]), ", ".join(row["requires"]) or "none",
         row["proof"], row["limits"]) for name, row in data["operations"].items()))
    yield "## Build routes"
    yield ""
    for option, values in data["build_options"].items():
        yield f"- `{option}`: {', '.join(values)}"
    yield ""
    yield from table(["Target, output and backend", "Extra tools", "Limits"], (
        (f"`{name}`", ", ".join(row["requires"]) or "none", row["limits"])
        for name, row in data["routes"].items()))
    for group, routes in data["groups"].items():
        yield f"- `--target {group}`: {', '.join(routes)}"
    yield ""
    timeout = data["timeout_ms"]
    yield (f"Timeouts accept {timeout['minimum']} to {timeout['maximum']:,} milliseconds. "
           f"The default is {timeout['default']:,} milliseconds.")
    yield ""
    yield from table(["Check", "Timeout", "Requirements", "Scope", "Limits"], (
        (f"`{name}`", f"`{row['timeout']}`", ", ".join(row["requires"]), row["proof"], row["limits"])
        for name, row in data["build_checks"].items()))
    yield "## Diagnostics"
    yield ""
    yield from table(["Code", "Unsupported requests"], (
        (f"`{code}`", ", ".join(f"`{item}`" for item in items))
        for code, items in data["unsupported"].items()))
    yield from table(["Request or result", "Status", "Exit", "Code"], (
        (name, row["status"], str(row["exit"]), row.get("code", "see above"))
        for name, row in data["outcomes"].items()))
    for code, detail in data["diagnostics"].items():
        yield f"- `{code}`: {detail}"


def check_guide(data, guide):
    examples = re.findall(r"^gilt .+$", guide, re.MULTILINE)
    if examples != [
        "gilt check examples/transfer.gilt --edition 1 --json",
        "gilt samples examples/transfer.gilt",
        "gilt prove examples/transfer.gilt --baseline examples/transfer.contracts.json --json",
    ]:
        raise ValueError("stale trial guide: check the type, example and proof commands")
    _, heading, content = guide.partition(HEADING)
    if heading + content != "\n".join(tables(data)) + "\n":
        raise ValueError("stale trial guide: review the inventory and run with --write-guide")


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--write-guide", action="store_true")
    args = parser.parse_args()
    try:
        data = json.loads(INVENTORY.read_text())
        check(data)
        guide = GUIDE.read_text()
        if args.write_guide:
            intro = guide.partition(HEADING)[0].rstrip()
            GUIDE.write_text(intro + "\n\n" + "\n".join(tables(data)) + "\n")
        else:
            check_guide(data, guide)
    except (OSError, KeyError, TypeError, ValueError) as error:
        raise SystemExit(f"trial capabilities: {error}") from error


if __name__ == "__main__":
    main()
