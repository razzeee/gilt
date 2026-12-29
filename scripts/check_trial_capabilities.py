import argparse
import json
from pathlib import Path
import re

import check_support
import compare_installed
import installed_coverage
import installed_workflows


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
    scopes = {
        "--help": "none",
        "init [PATH]": "none",
        "test [PATH]": "examples only",
        "verify [PATH]": "format, types, lint, examples and inline proof against the contract map",
        "samples SOURCE": "examples only",
        "fmt SOURCE": "none",
        "baseline SOURCE --out FILE": "inline",
        "prove SOURCE": "inline or --modular against callee contracts",
        "obligation SOURCE --function NAME --baseline TRUSTED.json --replay PROOF.json": "certificate replay only",
        "preview FILE --function NAME --baseline FILE --expect SHA256 --body EXPR": "static checks only",
        "workspace MODULES.json": "incremental type checks",
        "lsp": "editor diagnostics",
        "build --list-targets": "none",
        "build SOURCE --baseline FILE --out DIR": "inline against reviewed source or JSON",
        "build --source FILE --out DIR": "whole project verification before building one source",
        "runtime SOURCE --out OUTPUT": "runtime checks only",
        "runtime SOURCE --verify": "runtime source obligations",
        "bootstrap [STAGE] OUTPUT": "scanner rules",
        "rebuild OUTPUT": "scanner rules",
        "--require-replay FILE": "fresh certificate replay after source proof",
        "--require-translation-validation": "simulate all 256 inputs of one total u8 function returning u8 or bool",
    }
    for command, (file_case, _) in compare_installed.REVIEWED.items():
        scope = "check [PATH]" if "--edition" in file_case else file_case.removesuffix(" --json")
        report = compare_installed.CHECKS[command][1]
        if report.get("evidence_kind") == "exhaustive-verification":
            expected = "exhaustive and examples" if report["tests_passed"] else "exhaustive"
        else:
            expected = report["results"][0]["phase"] + " only"
        scopes[scope] = expected
    requests = operations | data["build_checks"]
    exact("proof scopes", requests, scopes)
    for name, row in requests.items():
        if row["proof"] != scopes[name]:
            raise ValueError(f"{name}: expected scope {scopes[name]}")


def check_requirements(data):
    git = "Git for --trusted-ref REF"
    build = ["Z3", "sha256sum", "selected build tools"]
    requirements = {
        "verify [PATH]": ["Z3", git],
        "baseline SOURCE --out FILE": ["Z3"],
        "prove SOURCE": ["Z3", "sha256sum for inline JSON and witness hashes"],
        "obligation SOURCE --function NAME --baseline TRUSTED.json --replay PROOF.json":
            ["sha256sum on PATH", "GILT_REPLAY_PRODUCER_SHA256"],
        "preview FILE --function NAME --baseline FILE --expect SHA256 --body EXPR": ["sha256sum"],
        "build SOURCE --baseline FILE --out DIR": build,
        "build --source FILE --out DIR": [*build, git],
        "runtime SOURCE --out OUTPUT": ["sha256sum", "CC or GCC with assembler and linker for C"],
        "runtime SOURCE --verify": ["Z3", "sha256sum"],
        "bootstrap [STAGE] OUTPUT": ["CC or GCC", "binutils", "libc headers", "GNU sed", "Z3"],
        "rebuild OUTPUT": ["Z3", "CC or GCC, binutils, libc headers and GNU sed for C"],
        "--require-replay FILE": ["GILT_REPLAY_PRODUCER_SHA256", "sha256sum"],
        "--require-translation-validation":
            ["GILT_TRANSLATION_CHECKER pointing to an absolute path to an independent checker"],
        "native exe c": ["CC or GCC", "assembler", "linker"],
        "web module javascript": ["Node.js"],
        "wasm module c": ["Clang with Wasm multivalue", "wasm-ld", "Node.js"],
    }
    for section in ("operations", "build_checks", "routes"):
        for name, row in data[section].items():
            exact(f"{name} requires", row["requires"], requirements.get(name, []))


def check_unsupported(data):
    commands = {entry.split()[0] for entry in compare_installed.COMMANDS | compare_installed.PROJECT
                if entry != "(no arguments)"}
    commands.update(entry.split()[0] for entry in compare_installed.STANDALONE
                    if entry.startswith(("bootstrap ", "rebuild ")))
    supported = {entry.split()[0] for entry in data["operations"]}
    exact("installed commands", [*supported, *data["unsupported"]["unsupported-command"]], commands)
    expected = {
        "unsupported-option": {
            *(f"--cli-version 2 {name}" for name in compare_installed.VERSIONED),
            "fmt --diff", "build --view", "test --examples", "samples --json", "baseline --json",
            "baseline --pin-dependencies", "obligation --generate", "obligation --check",
            "obligation --out", "verify --changed-since", "verify --reviewed-comments",
        },
        "unsupported-target": {"both", "linux-x86_64", "linux-arm64", "macos-arm64", "macos-x86_64",
                               "windows-arm64", "windows-x86_64"},
        "unsupported-backend": {"llvm", "web with explicit backend", "wasm with explicit backend", "native object c"},
        "unsupported-emit": check_support.UNSUPPORTED | {
            "web object", "wasm object", "sharedlib", "staticlib", "runtime module",
        },
        "unsupported-proof": {
            "preview --prove", "verify --modular", "prove --emit", "baseline --modular", "build --modular",
            "translation outside native exe direct", "Boolean translation input",
            "replay outside the Boolean fragment", "string content reasoning",
        },
        "unsupported-limit": {"arithmetic budget exhausted"},
    }
    exact("unsupported codes", data["unsupported"], [*expected, "unsupported-command"])
    for code, requests in expected.items():
        exact(code, data["unsupported"][code], requests)


def check(data):
    if data["schema_version"] != 1:
        raise ValueError("unknown capability schema")
    check_unsupported(data)
    required = {flag for flags in compare_installed.REQUIRED for flag in flags.split()
                if flag in installed_coverage.OPTIONS}
    checks = data["build_checks"]
    exact("required build checks", [flag for name, row in checks.items()
                                    for flag in (name.split()[0], row["timeout"])], required)
    check_operations(data)
    exact("build routes", data["routes"], check_support.INSTALLED)
    check_requirements(data)
    options = data["build_options"]
    targets = {route.split()[0] for route in check_support.INSTALLED}
    exact("targets", options["--target"], targets | {"all"})
    exact("emits", options["--emit"], {route.split()[1] for route in check_support.INSTALLED})
    exact("backends", options["--backend"],
          {route.split()[2] for route in check_support.INSTALLED if route.startswith("native ")})
    exact("target groups", data["groups"], check_support.INSTALLED_ALL)
    for group, routes in check_support.INSTALLED_ALL.items():
        exact(group, data["groups"][group], routes)
    check_outcomes(data["outcomes"])


def check_outcomes(outcomes):
    expected = {"unsupported request by default": {"status": "invalid", "exit": 2}}
    for request, (_, steps) in installed_workflows.exhaustive_cases():
        if request in ("exhaustive domain above 65536", "unsupported exhaustive domain"):
            step, = steps
            report = step.stdout
            expected[request] = {
                "status": report["status"], "function_status": report["functions"][0]["status"],
                "exit": step.code, "code": report["diagnostics"][0]["code"],
            }
    for request in ("unsupported translation route", "Boolean translation input",
                    "string content reasoning", "unsupported replay function"):
        expected[request] = {"status": "invalid", "exit": 1 if request == "unsupported replay function" else 2,
                             "code": "unsupported-proof"}
    for request, code, exit_status in (
        ("prove inline timeout or unknown", "proof-inconclusive", 2),
        ("prove modular timeout or unknown", "incomplete", 2),
        ("replay timeout", "proof-incomplete", 1),
        ("translation timeout", "proof-incomplete", 2),
        ("prove missing Z3", "missing-dependency", 2),
        ("verify missing Z3", "missing-dependency", 3),
        ("build missing C compiler or Node.js", "missing-dependency", 2),
        ("check arithmetic budget exhausted", "unsupported-limit", 2),
    ):
        expected[request] = {"status": "incomplete", "exit": exit_status, "code": code}
    exact("outcomes", outcomes, expected)
    for request, row in expected.items():
        if outcomes[request] != row:
            raise ValueError(f"{request}: expected {row}")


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
    yield from table(["Request or result", "Status", "Function status", "Exit", "Code"], (
        (name, row["status"], row.get("function_status", ""), str(row["exit"]), row.get("code", "see above"))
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
