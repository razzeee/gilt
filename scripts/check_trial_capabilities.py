import argparse
import json
from pathlib import Path
import re

import check_support
import compare_installed
import installed_coverage
import installed_workflows
from compiler_version import read_version
from trial_inputs import host_description


ROOT = Path(__file__).resolve().parents[1]
INVENTORY = ROOT / "bootstrap/capabilities.json"
GUIDE = ROOT / "docs/trial-capabilities.md"
RESPONSE = ROOT / "bootstrap/response.gilt"
SKILL = ROOT / "skills/gilt-standalone/SKILL.md"
HEADING = "## Operations"
INTRO = """# Standalone gilt trial

The [capability inventory](../bootstrap/capabilities.json) describes the
standalone driver. It records supported requests, including ones that need
extra tools. It makes no claim about a particular installation. Run
`gilt build --list-targets` to check local tools. Keep the driver and its
siblings together. See [the standalone workflow](profiling.md#standalone-compiler)
for build and relocation instructions.

## Try the selected compiler offline

Use the full path to the standalone executable for `gilt` in these examples.
Run `gilt --version` to identify it, `gilt --help` for the synopsis and
`gilt skills` for the [standalone skill](../skills/gilt-standalone/SKILL.md).
Save its example as `keep.gilt`. Run `gilt samples keep.gilt` for one
example and `gilt check keep.gilt --json` for all 256 inputs. These commands
need no checkout, solver or development tools.

## Choosing a check

With the repository examples available, run:

```sh
gilt check examples/transfer.gilt --edition 1 --json
gilt samples examples/transfer.gilt
gilt prove examples/transfer.gilt --baseline examples/transfer.contracts.json --json
```

The first command checks types. The second runs the named examples. The
third uses Z3 to prove the source against reviewed contracts. Put `z3` on
`PATH` or set `GILT_Z3`. Inline JSON reports and witness hashes need
`sha256sum`. A successful modular JSON proof does not need it.
Without `--edition 1`, the first command attempts exhaustive verification.
The transfer functions take `u64` inputs, so that check stays inconclusive.

Where supported, use `--json` for a single document and `--jsonl` for
project events. Omit `--json` for `runtime`. Adding it returns an `invalid`
JSON report with `unsupported-option` and exits 2.
Require a final summary with exit 0 and check the reported scope.
`gilt check FILE --json` enumerates inputs. `gilt check FILE --jsonl`
checks types only. Use `gilt --cli-version 2 check PATH` to list selected
files and skipped checks. Version 2 separates symbolic proof, enumeration
and examples. Review the selected policy before relying on a result.

An unsupported request normally reports `invalid` and exits 2. Unsupported
replay functions exit 1. An exhaustive check exits 1 with status `failed`
if a function exceeds the input limit or has an unsupported input type.
The function's status is `inconclusive` in both cases.

For `unsupported-limit`, check the status. One replay certificate requires
a single source, so a multi-file replay request is `invalid`. Exhausting the
arithmetic budget during `check` leaves the result `incomplete`. Both exit 2.

Human diagnostics show codes in brackets when available. A runtime
`cannot prove` diagnostic has no code. It may include an abstract model
that gilt has not replayed.

When `runtime` hashes proof inputs, compiler components or build evidence,
`sha256sum` exit 126 or 127 means `missing-dependency`. Exit 124 gives
`proof-incomplete` with a hash timeout message. Other hash errors give
`proof-incomplete` with a hash failure message. In each case gilt reports
`incomplete` and exits 2.

Read the JSON `status` for the overall result. For `prove`, a Z3 version
timeout or an inline hash timeout gives `proof-incomplete`. An inline
solver timeout or `unknown` gives
`proof-inconclusive`. Both codes mean `incomplete` and exit 2. See the
[outcome table under Diagnostics](#diagnostics) for other checks.
Never treat missing output as proof.

Where to find a JSON diagnostic code:

- Read `diagnostics[].code` for argument errors and file checks or proofs.
- Read the top-level `code` for missing build tools, translation validation
  failures and standalone `obligation` replay failures.
- For a build, read `source_proof.diagnostics[].code` for source proof
  errors and `replay.code` for replay errors. An unsupported replay function
  sets `status` and `replay.status` to `invalid`. A replay timeout, a hash
  timeout or a missing `sha256sum` during replay sets both to `incomplete`.
  Other hash execution errors set both to `failed` without a code.
  All these cases exit 1 and set `certificate_replay` to `failed`.
- For projects, read `results[].code` next to `detail` or
  `results[].diagnostic.code` for a nested diagnostic. In a JSONL diagnostic
  event, read `result.diagnostic.code`.

## Building

Select Linux ARM64, macOS and Windows targets individually. For a single file,
repeat `--target` to combine `native`, `web` and `wasm`. The standalone
driver excludes cross-builds from `all`. Omit `--backend` for web,
Wasm and mixed groups. The driver publishes the group only after every
target passes its checks. Source proof does not verify generated code.
Request replay or translation validation explicitly and inspect each
result separately. Each timeout option requires its corresponding check.

When the translation checker exits 1, the build exits 2. Read `checker_output`
for the checker's response. If it violates the refusal format in the build
checks table, the build reports `failed` without a diagnostic code.

Run `python3 scripts/check_trial_capabilities.py` to check this guide.
Use `--write-guide` to update the guide after reviewing the inventory.

"""


def exact(label, actual, expected):
    difference = set(actual) ^ set(expected)
    if difference or len(actual) != len(expected):
        raise ValueError(f"{label}: different or duplicate entries: {sorted(difference)}")


def render_guidance(response):
    start = response.index('    if arg_is(1,"guidance") {')
    end = response.index("\n    }\n", start)
    skill = SKILL.read_bytes().decode()
    if not skill.endswith("\n") or any(c in skill for c in ('"', "\\", "\r")):
        raise ValueError("standalone skill: use LF-terminated lines without double quotes or backslashes")
    block = "\n".join([
        '    if arg_is(1,"guidance") {',
        '        print("exit 0");',
        '        if arg_is(4,"skills") {',
        *(f'            print("{line}");' for line in skill.splitlines()),
        '        } else {',
        f'            print("gilt {read_version(ROOT)}");',
        '        }',
    ])
    return response[:start] + block + response[end:]


def check_guidance(data, response):
    if response != render_guidance(response):
        raise ValueError("stale standalone version or skill: review and run with --write-guide")
    commands = {request.split()[0] for request in data["operations"]}
    reviewed = {
        "--version", "--help", "samples keep.gilt", "check keep.gilt --json", "check FILE",
        "test FILE", "check FILE --edition 1", "test PATH", "verify", "lsp",
        "check FILE --json", "check FILE --jsonl", "--cli-version 2 check PATH",
        "--cli-version 2 prove PATH", "exhaustive PATH", "--cli-version 2 test PATH",
        "--cli-version 2 build PATH --out DIR", "--cli-version 2 verify PATH --trusted-ref HEAD",
        "baseline FILE --pin-dependencies --out TRUSTED.json",
        "prove FILE --baseline TRUSTED.json", "build --list-targets",
        "runtime probe.gilt --backend c --library ABSOLUTE_PATH --out probe",
        "runtime narrow.gilt --emit module --out modules",
        "init counter --app counter",
        "replay counter increment increment",
        "package consumer --store DIR --workspace modules.json --locked 1.0.0 --baseline trusted.gilt --json",
        "package api --json",
        "docs", "docs --json", "docs --open", "docs --store DIR", "docs --check",
        "package baseline --store DIR --json",
        "package diff --store DIR --json",
        "package bump --store DIR --json",
        "package publish --store DIR --json",
        "init checklist --app checklist",
        "init catalog --app catalog",
        "replay checklist checks__tests_passed",
        "replay catalog query=Tokyo query=missing query=",
        "build counter --target native --out desktop",
        "build counter --target web --out site-out",
        "build counter --target native --target web --out pair",
        "build catalog --target server --out catalog-site",
    }
    for request in re.findall(r"(?:^[ \t]*|`)gilt ([^`\n]+)", SKILL.read_text(), re.M):
        if request.split()[0] not in commands or request not in reviewed:
            raise ValueError(f"unavailable standalone skill command: {request}")


def check_operations(data):
    operations = data["operations"]
    driver = RESPONSE.read_text().split('    if arg_is(1,"guidance")')[0]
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
        if name == "docs [PROJECT]":
            formats += ["json"]
        elif name.endswith(" [PATH]"):
            formats += ["json", "jsonl"]
        elif name.startswith(("package ", "check ", "test ", "prove ", "obligation ", "build PROJECT", "build SOURCE", "build --source",
                              "runtime SOURCE --verify")):
            formats += ["json"]
        elif name.startswith(("preview ", "runtime SOURCE --emit ")):
            formats = ["json"]
        elif name == "lsp":
            formats = ["json-rpc"]
        elif name.startswith(("workspace ", "replay ")):
            formats = ["jsonl"]
        exact(f"{name} formats", row["formats"], formats)
    scopes = {
        "--help": "none",
        "--version": "none",
        "-V": "none",
        "skills": "none",
        "init [PATH]": "none",
        "init DIR --app counter|checklist|catalog": "none",
        "docs [PROJECT]": "inline proof of current source contracts",
        "package consumer [PROJECT] --store DIR --workspace MODULES.json --locked VERSION --baseline TRUSTED.gilt": "inline and modular caller proofs",
        "package api [PROJECT]": "types only",
        "package baseline [PROJECT] --store DIR": "project verification against candidate contracts",
        "package diff [PROJECT] --store DIR": "candidate verification, public layouts and scalar contract comparison",
        "package bump [PROJECT] --store DIR": "candidate verification, public layouts and scalar contract comparison",
        "package publish [PROJECT] --store DIR": "candidate verification, public layouts and scalar contract comparison",
        "test [PATH]": "examples only",
        "--cli-version 2 check [PATH]": "types only",
        "--cli-version 2 prove [PATH]": "inline symbolic proof",
        "--cli-version 2 exhaustive [PATH]": "exhaustive",
        "exhaustive [PATH]": "exhaustive",
        "--cli-version 2 test [PATH]": "examples only",
        "--cli-version 2 build [PATH]": "source proof against reviewed contracts",
        "--cli-version 2 verify [PATH]": "protected project verification",
        "verify [PATH]": "format, types, lint, examples and inline proof against the contract map",
        "samples SOURCE": "examples only",
        "replay PROJECT [BUTTON ...]": "execution only for local data. Live search first proves the ticket policy",
        "build PROJECT --target native --out DIR": "project verification before native compilation",
        "build PROJECT --target web --out DIR": "project verification before web publication",
        "build PROJECT --target server --out DIR": "project verification before server publication",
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
        "runtime SOURCE --emit module --out DIR": "runtime checks only",
        "runtime SOURCE --emit sharedlib --out DIR": "runtime checks only",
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


def check_limits(data):
    limits = {
        "--help": "Also -h. Use --help after init, check, test, verify, workspace or build for the same synopsis.",
        "--version": "Print the compiler version.",
        "-V": "Same as --version.",
        "skills": "Print the standalone guide and offline example.",
        "init [PATH]": "Create an edition 1 project with sample contracts and trusted examples.",
        "init DIR --app counter|checklist|catalog":
            "Create a new directory with the selected application and reviewed contracts.",
        "docs [PROJECT]": "Edition 1 package exports only. Preview generation can succeed with failed or incomplete proofs.",
        "package consumer [PROJECT] --store DIR --workspace MODULES.json --locked VERSION --baseline TRUSTED.gilt": "One locked module and one direct caller module with independent requirements.",
        "package api [PROJECT]": "Inspect explicit function exports of an edition 1 package with a stable semantic version.",
        "package baseline [PROJECT] --store DIR": "Read a trusted local history and check a candidate without publishing.",
        "package diff [PROJECT] --store DIR": "Unsupported promises and inconclusive proofs block a version recommendation.",
        "package bump [PROJECT] --store DIR": "Only changes package.version after a complete comparison.",
        "package publish [PROJECT] --store DIR": "Requires local publisher approval and atomic directory exchange.",
        "check FILE": "Put the file first. Skip named examples.",
        "test FILE": "Put the file first. Passing examples cannot complete an inconclusive check.",
        "check [PATH]": "Select an edition 1 project or part of it. For one file use --edition 1, --jsonl or check --json FILE.",
        "--cli-version 2 check [PATH]": (
            "Report the selected file, selection or project and list the skipped checks."
        ),
        "--cli-version 2 prove [PATH]": "Skip examples and baseline checks. An incomplete proof exits 3.",
        "--cli-version 2 exhaustive [PATH]": "Skip examples. Domains above 65536 inputs leave verification incomplete.",
        "exhaustive [PATH]": "Skip examples. Domains above 65536 inputs leave verification incomplete.",
        "--cli-version 2 test [PATH]": (
            "Select source and independent examples with --filter or --exact. "
            "Use --examples for one file without configured examples."
        ),
        "--cli-version 2 build [PATH]": (
            "Require --out and a new directory. Use --baseline for a file and the contract map for projects."
        ),
        "--cli-version 2 verify [PATH]": (
            "Require --trusted-ref. Pin contract helpers and check scalar induction. "
            "Use --allow-compatible for integer and Boolean contracts. "
            "Protected builds require exact contracts and replay or direct executable validation."
        ),
        "test [PATH]": (
            "Use --edition 1 or --jsonl for a file. Choose one of --filter TEXT, --exact ID or --failed. "
            "Trusted examples still run for selected files. --list skips execution. --show-output adds details."
        ),
        "verify [PATH]": (
            "Edition 1 only. A file or subdirectory verifies a selection. "
            "Require project scope for the whole project. No modular verification. "
            "The only supported verify.proof policy is required."
        ),
        "samples SOURCE": "Check contracts only on calls the examples make.",
        "build PROJECT --target native --out DIR":
            "Linux x86-64. Add --target web to publish native/ and web/ together in a new directory.",
        "build PROJECT --target web --out DIR":
            "One application entry with controls, layouts and local or live lists. Serve the new output directory over HTTP.",
        "build PROJECT --target server --out DIR":
            "Local or live catalog with an http_status handler. Run server.mjs on loopback.",
        "replay PROJECT [BUTTON ...]": (
            "One application source. Emit the initial frame and each committed update. "
            "At most 65536 messages per activation."
        ),
        "fmt SOURCE": "Refuse comments. Use --check to avoid rewriting the file.",
        "baseline SOURCE --out FILE": (
            "Write new JSON contracts after proof. Add --pin-dependencies to record helper definitions and bindings. "
            "Review independently before use."
        ),
        "prove SOURCE": (
            "Optional --baseline FILE pins signatures and contracts. A reviewed source also pins examples. "
            "--recheck SOURCE requires --modular. String proofs require inline mode and exclude calls in "
            "preconditions. Use string lengths or bounds. Only examples can compare content."
        ),
        "obligation SOURCE --function NAME --baseline TRUSTED.json --replay PROOF.json": (
            "Replay boolean-split-v1 for call-free Boolean expressions. At most 12 parameters, "
            "4194304 certificate bytes and 8388608 violation bytes times cases. No generation or executable check."
        ),
        "preview FILE --function NAME --baseline FILE --expect SHA256 --body EXPR": (
            "Use a JSON baseline. Repeat --body for more attempts. Add --workspace MODULES.json for imports. "
            "--no-replay is optional. No --prove."
        ),
        "workspace MODULES.json": "One response per notification. No project summary.",
        "lsp": "Open documents only. Run prove separately.",
        "build --list-targets": "Reports tool availability. Does not build a program.",
        "build SOURCE --baseline FILE --out DIR":
            "Use a fresh directory. Source baselines also pin examples. No --trusted-ref.",
        "build --source FILE --out DIR": (
            "Run at the project root with an exact project-relative source ID and a fresh directory. "
            "The project supplies the baseline."
        ),
        "runtime SOURCE --out OUTPUT": (
            "Choose --backend c or direct. Both accept fixed u64 arrays and exclude bytes, slice, "
            "budget and task scopes. No library output. Only C builds without --verify accept "
            "--library FILE for external u32 calls. Successful builds are silent and write "
            "program and build.json. With --verify, build.json includes the proof in source_proof. "
            "Otherwise its status is not-run. Failures send human diagnostics to stderr and exit 2."
        ),
        "runtime SOURCE --emit module --out DIR": (
            "Export pure functions supported by both module targets. No contracts, generics, recursion, "
            "--verify or --backend. Success prints build.json and publishes program.mjs and program.wasm together."
        ),
        "runtime SOURCE --emit sharedlib --out DIR": (
            "Export pure functions over bool, u8, u64, records and variants of 1 to 1024 words. "
            "No contracts, generics, recursion, --verify or direct backend. "
            "Check gilt_abi_version() == 2 before calling gilt_v2_*."
        ),
        "runtime SOURCE --verify": (
            "Optional --baseline FILE must be a separate source. Supply at least one obligation. "
            "Excludes growing tables, unannotated loops, quantified invariants, file input and string arguments. "
            "Without --out, success writes JSON to stdout automatically. "
            "Failures send human diagnostics to stderr and exit 2. "
            "Add --out OUTPUT for a silent checked build with the usual backend requirements."
        ),
        "bootstrap [STAGE] OUTPUT": "Use a fresh directory and the bundled C seed or a previous compiler executable.",
        "rebuild OUTPUT":
            "Use a fresh directory. --backend c compiles the launcher. --backend direct copies the installed launcher.",
        "--require-replay FILE": (
            "One source with one call-free Boolean function. Use the obligation replay limits. "
            "If set, GILT_REPLAY_CHECKER must be an absolute path to identical driver bytes."
        ),
        "--require-translation-validation": (
            "One native direct executable only. This check does not execute the program. "
            "To refuse validation, the checker must write one UTF-8 JSON object to stdout and exit 1. "
            "Use unique keys and at most 128 fields per object, including nested objects. "
            'Set the top-level `translation_validation` to `"unsupported"`. '
            "Omit `inputs_checked` or set it to integer zero at the top level."
        ),
        "native exe c":
            "Default. Run examples at startup. Only this route builds string labels. C callers must satisfy preconditions.",
        "native exe direct": "Up to 256 functions. Check startup with empty input. Run examples separately.",
        "macos-arm64 exe direct": "One unary u8 arithmetic function without requires. Select this target alone. No execution.",
        "macos-x86_64 exe direct": "One unary u8 arithmetic function without requires. Select this target alone. No execution.",
        "macos-arm64 sharedlib llvm": (
            "One bool or u8 identity or literal. Optional requires x for bool or requires x > N for u8 with N below 255. "
            "Select this target alone. No execution."
        ),
        "linux-arm64 exe direct": "One unary u8 arithmetic function without requires. Single target only. No execution.",
        "linux-arm64 object direct": (
            "One bool, u8 or u64 identity or literal of the same type. For u64 omit requires or use requires x > 0. "
            "Single target only. No execution."
        ),
        "linux-arm64 sharedlib direct": (
            "One or more functions with the linux-arm64 object limits. Check gilt_abi_version() == 1. "
            "Single target only. No execution."
        ),
        "windows-x86_64 exe direct": (
            "One u8 or u64 identity or literal of the same type without requires. Single target only. No execution."
        ),
        "windows-arm64 exe direct": (
            "One u8 or u64 identity or literal of the same type without requires. Single target only. No execution."
        ),
        "windows-x86_64 sharedlib llvm": (
            "One bool or u8 identity or literal of the same type. Optional requires x for bool or requires x > N "
            "for u8 with N below 255. Single target only. Link program.lib and load program.dll. No execution."
        ),
        "native exe llvm": (
            "Functions over bool and signed or unsigned 8, 16, 32 or 64-bit integers. "
            "No requires or decreases. Clang lowers the checked C expressions to program.ll. "
            "Check startup with empty input."
        ),
        "native sharedlib llvm": (
            "One Option or Result input with bool, u8 or u64 payloads. Return it unchanged or match it "
            "and construct each result with a bound payload, a literal or None. No requires or decreases. "
            "Check gilt_abi_version() == 1 before calling gilt_v1_*. No execution."
        ),
        "native sharedlib c": (
            "Functions over bool and signed or unsigned 8, 16, 32 or 64-bit integers. "
            "Call gilt_c_v1_* with int64_t for signed values and uint64_t otherwise. "
            "Pass the output pointer last. No execution."
        ),
        "native object direct": (
            "One bool or u8 identity or literal, or a tagged identity with bool, u8 or u64 payloads. "
            "Only u8 accepts requires x > N with N below 255. No execution."
        ),
        "native staticlib direct": (
            "One or more functions with the same restrictions as native object direct. "
            "Link libprogram.a after the caller objects. No execution."
        ),
        "native sharedlib direct": (
            "Same functions as native staticlib direct. Load libprogram.so and check gilt_abi_version() == 1 "
            "before calling gilt_v1_*. No execution."
        ),
        "web module javascript": (
            "Load and run examples. Use Number through 32 bits and BigInt for 64-bit integers. "
            "Tagged payloads support bool, u8 or u64."
        ),
        "wasm module c": "No preconditions or string signatures. Validate the module without running it.",
    }
    for section in ("operations", "build_checks", "routes"):
        for name, row in data[section].items():
            if row["limits"] != limits[name]:
                raise ValueError(f"{name}: expected limits: {limits[name]}")


def check_requirements(data):
    git = "Git for --trusted-ref REF"
    build = ["Z3", "sha256sum", "selected build tools"]
    requirements = {
        "verify [PATH]": ["Z3", git],
        "--cli-version 2 prove [PATH]": ["Z3"],
        "--cli-version 2 build [PATH]": build,
        "--cli-version 2 verify [PATH]": ["Z3", "Git"],
        "init DIR --app counter|checklist|catalog": ["Node.js"],
        "docs [PROJECT]": ["Node.js", "Z3 for proofs", "xdg-open for --open"],
        "package consumer [PROJECT] --store DIR --workspace MODULES.json --locked VERSION --baseline TRUSTED.gilt": ["Node.js", "Z3"],
        "package api [PROJECT]": ["Node.js"],
        "package baseline [PROJECT] --store DIR": ["Node.js", "Z3"],
        "package diff [PROJECT] --store DIR": ["Node.js", "Z3"],
        "package bump [PROJECT] --store DIR": ["Node.js", "Z3"],
        "package publish [PROJECT] --store DIR": ["Node.js", "Z3", "flock", "GNU mv --exchange --no-copy"],
        "lsp": ["Node.js for application bindings"],
        "replay PROJECT [BUTTON ...]": ["Node.js", "Z3 and sha256sum for live search"],
        "build PROJECT --target native --out DIR": [
            "Node.js", "Z3", "GCC", "pkg-config", "GTK 4 development files",
            "sha256sum, libcurl 7.68 and JSON-GLib 1.10 development files for live search"],
        "build PROJECT --target web --out DIR": ["Node.js", "Z3", "sha256sum for live search"],
        "build PROJECT --target server --out DIR": ["Node.js", "Z3", "sha256sum for live search"],
        "baseline SOURCE --out FILE": ["Z3"],
        "prove SOURCE": ["Z3", "sha256sum for inline JSON and witness hashes"],
        "obligation SOURCE --function NAME --baseline TRUSTED.json --replay PROOF.json":
            ["sha256sum on PATH", "GILT_REPLAY_PRODUCER_SHA256"],
        "preview FILE --function NAME --baseline FILE --expect SHA256 --body EXPR": ["sha256sum"],
        "build SOURCE --baseline FILE --out DIR": build,
        "build --source FILE --out DIR": [*build, git],
        "runtime SOURCE --out OUTPUT": ["sha256sum", "CC or GCC with assembler and linker for C"],
        "runtime SOURCE --emit module --out DIR": ["sha256sum", "Clang with Wasm multivalue", "wasm-ld", "Node.js"],
        "runtime SOURCE --emit sharedlib --out DIR": ["sha256sum", "Linux x86-64 C compiler and linker"],
        "runtime SOURCE --verify": ["Z3", "sha256sum"],
        "bootstrap [STAGE] OUTPUT": ["CC or GCC", "binutils", "libc headers", "GNU sed", "Z3"],
        "rebuild OUTPUT": ["Z3", "CC or GCC, binutils, libc headers and GNU sed for C"],
        "--require-replay FILE": ["GILT_REPLAY_PRODUCER_SHA256", "sha256sum"],
        "--require-translation-validation":
            ["GILT_TRANSLATION_CHECKER pointing to an absolute path to an independent checker"],
        "native exe c": ["CC or GCC", "assembler", "linker"],
        "native exe llvm": ["Clang 15 or newer", "ld.bfd"],
        "macos-arm64 exe direct": ["Clang 15 or newer", "ld64.lld"],
        "macos-x86_64 exe direct": ["Clang 15 or newer", "ld64.lld"],
        "macos-arm64 sharedlib llvm": ["Clang 15 or newer", "ld64.lld"],
        "native sharedlib llvm": ["Clang 15 or newer", "ld.bfd"],
        "native sharedlib c": ["CC or GCC", "assembler", "linker"],
        "native sharedlib direct": ["ld"],
        "windows-x86_64 sharedlib llvm": ["Clang 15 or newer", "lld-link"],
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
    commands.update(("replay", "package", "docs"))
    supported = {entry.removesuffix(" [PATH]") if entry.startswith("--cli-version ") else entry.split()[0]
                 for entry in data["operations"]}
    commands.update(f"--cli-version 2 {name}" for name in compare_installed.VERSIONED)
    exact("installed commands", [*supported, *data["unsupported"]["unsupported-command"]], commands)
    expected = {
        "unsupported-option": {
            "fmt --diff", "build --view", "test --examples", "samples --json", "baseline --json",
            "runtime --json", "obligation --out", "verify --changed-since", "verify --reviewed-comments",
        },
        "unsupported-target": {"both", "linux-x86_64"},
        "unsupported-backend": {"runtime llvm", "web with explicit backend", "wasm with explicit backend",
                                "native object c", "native staticlib c", "native object llvm", "native staticlib llvm"},
        "unsupported-emit": check_support.UNSUPPORTED | {
            "web object", "wasm object", "web sharedlib", "wasm sharedlib", "web staticlib", "wasm staticlib",
            "runtime module with --verify or --backend", "prove --emit",
        },
        "unsupported-proof": {
            "preview --prove", "verify --modular", "baseline --modular", "build --modular",
            "verify.proof other than required", "unsupported runtime verification",
            "runtime verification without obligations",
            "obligation --generate", "obligation --check",
            "translation outside native exe direct", "Boolean translation input",
            "replay outside the Boolean fragment", "string content reasoning",
        },
        "unsupported-limit": {"multi-file replay", "arithmetic budget exhausted"},
    }
    exact("unsupported codes", data["unsupported"], [*expected, "unsupported-command"])
    for code, requests in expected.items():
        exact(code, data["unsupported"][code], requests)


def check_constraints(data):
    host = host_description()
    if data["host"] != host:
        raise ValueError(f"expected host: {host}")
    constraints = {
        "exhaustive": {
            "types": ["bool", "u8", "i8", "u16", "i16", "Option<bool>", "Option<u8>", "Option<i8>",
                      "Result<bool,bool>", "Result<bool,u8>", "Result<bool,i8>", "Result<u8,bool>", "Result<u8,u8>",
                      "Result<u8,i8>", "Result<i8,bool>", "Result<i8,u8>", "Result<i8,i8>"],
            "inputs_before_preconditions": 65536,
        },
        "timeout_ms": {"minimum": 0, "maximum": 60000, "default": 10000},
        "budgets": {
            "GILT_TOKEN_BYTES": "Positive byte limit for token text.",
            "GILT_ARITHMETIC_WORDS": "Positive word limit for mathematical integers during example execution.",
        },
        "diagnostics": {
            "missing-dependency": "Install the required tool or configure its path before retrying.",
            "proof-incomplete": (
                "The Z3 version check, hashing, replay or translation validation timed out. "
                "Runtime verification also uses this code for solver timeouts, unknown answers, "
                "malformed responses, failed model extraction and other hash errors."
            ),
            "proof-inconclusive": (
                "An inline timeout or unknown answer leaves the proof incomplete. "
                "Project proofs also use this code for undecided obligations."
            ),
            "incomplete": "The modular solver timed out or answered unknown, or hashing failed during inline proof.",
            "contract-insufficient": "The caller needs a stronger callee guarantee.",
            "verification-limit": "The input count exceeds the exhaustive limit.",
            "legacy-source": "Rename the file to use the .gilt extension.",
        },
    }
    for section, fields in constraints.items():
        exact(section, data[section], fields)
        for key, expected in fields.items():
            actual = data[section][key]
            if type(actual) is not type(expected) or actual != expected:
                raise ValueError(f"{section}.{key}: expected {expected}")


def check(data, response=None):
    if type(data["schema_version"]) is not int or data["schema_version"] != 1:
        raise ValueError("unknown capability schema")
    check_constraints(data)
    check_unsupported(data)
    required = {flag for flags in compare_installed.REQUIRED for flag in flags.split()
                if flag in installed_coverage.OPTIONS}
    checks = data["build_checks"]
    exact("required build checks", [flag for name, row in checks.items()
                                    for flag in (name.split()[0], row["timeout"])], required)
    for name, row in checks.items():
        if f"{name} {row['timeout']} N" not in compare_installed.REQUIRED:
            raise ValueError(f"{name}: unexpected timeout flag {row['timeout']}")
    check_operations(data)
    check_guidance(data, RESPONSE.read_text() if response is None else response)
    exact("build routes", data["routes"], check_support.INSTALLED)
    check_requirements(data)
    check_limits(data)
    options = data["build_options"]
    exact("build options", options, ("--target", "--emit", "--backend"))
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
    expected = {
        "unsupported request by default": {"status": "invalid", "exit": 2},
        "runtime --json": {"status": "invalid", "exit": 2, "code": "unsupported-option"},
        "multi-file replay": {"status": "invalid", "exit": 2, "code": "unsupported-limit"},
    }
    for request, (_, steps) in installed_workflows.exhaustive_cases():
        if request in ("exhaustive domain above 65536", "unsupported exhaustive domain"):
            step, = steps
            report = step.stdout
            expected[request] = {
                "status": report["status"], "function_status": report["functions"][0]["status"],
                "exit": step.code, "code": report["diagnostics"][0]["code"],
            }
    for request in ("unsupported translation route", "Boolean translation input",
                    "verify.proof other than required", "unsupported runtime verification",
                    "runtime verification without obligations",
                    "string content reasoning", "unsupported replay function"):
        expected[request] = {"status": "invalid", "exit": 1 if request == "unsupported replay function" else 2,
                             "code": "unsupported-proof"}
    for request, code, exit_status in (
        ("prove Z3 version timeout", "proof-incomplete", 2),
        ("prove inline timeout or unknown", "proof-inconclusive", 2),
        ("prove modular timeout or unknown", "incomplete", 2),
        ("replay timeout", "proof-incomplete", 1),
        ("translation timeout", "proof-incomplete", 2),
        ("prove missing Z3", "missing-dependency", 2),
        ("prove inline missing sha256sum", "missing-dependency", 2),
        ("prove inline hash error", "incomplete", 2),
        ("prove inline hash timeout", "proof-incomplete", 2),
        ("replay missing sha256sum", "missing-dependency", 1),
        ("replay hash timeout before deadline", "proof-incomplete", 1),
        ("verify missing Z3", "missing-dependency", 3),
        ("runtime solver timeout or unknown", "proof-incomplete", 2),
        ("runtime malformed solver response", "proof-incomplete", 2),
        ("runtime model extraction failure", "proof-incomplete", 2),
        ("runtime missing or unexecutable Z3", "missing-dependency", 2),
        ("runtime missing or unexecutable C compiler", "missing-dependency", 2),
        ("runtime missing or unexecutable sha256sum", "missing-dependency", 2),
        ("runtime hash timeout", "proof-incomplete", 2),
        ("runtime other hash error", "proof-incomplete", 2),
        ("build missing C compiler or Node.js", "missing-dependency", 2),
        ("check arithmetic budget exhausted", "unsupported-limit", 2),
    ):
        expected[request] = {"status": "incomplete", "exit": exit_status, "code": code}
    expected["replay hash error before deadline"] = {"status": "failed", "exit": 1, "code": None}
    expected["valid translation refusal"] = {
        "status": "invalid", "exit": 2, "code": "unsupported-proof", "translation_validation": "unsupported",
    }
    expected["malformed translation refusal"] = {
        "status": "failed", "exit": 2, "code": None, "translation_validation": "failed",
    }
    for request in ("unsupported replay function", "replay missing sha256sum",
                    "replay hash error before deadline", "replay hash timeout before deadline", "replay timeout"):
        expected[request]["certificate_replay"] = "failed"
    exact("outcomes", outcomes, expected)
    for request, row in expected.items():
        if outcomes[request] != row or type(outcomes[request]["exit"]) is not int:
            raise ValueError(f"{request}: expected {row}")


def table(headers, rows):
    yield "| " + " | ".join(headers) + " |"
    yield "|" + " --- |" * len(headers)
    for row in rows:
        yield "| " + " | ".join(cell.replace("|", r"\|") for cell in row) + " |"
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
    yield from table(["Request or result", "Status", "Function status", "Exit", "Code",
                      "`certificate_replay`", "`translation_validation`"], (
        (name, row["status"], row.get("function_status", ""), str(row["exit"]),
         row.get("code", "see above") or "none", row.get("certificate_replay", ""),
         row.get("translation_validation", ""))
        for name, row in data["outcomes"].items()))
    for code, detail in data["diagnostics"].items():
        yield f"- `{code}`: {detail}"


def render_guide(data):
    return INTRO + "\n".join(tables(data)) + "\n"


def check_guide(data, guide):
    if guide != render_guide(data):
        raise ValueError("stale trial guide: review the inventory and run with --write-guide")


def render_starters():
    starters = {}
    for name in ("counter", "checklist", "catalog"):
        root = ROOT / "examples" / name
        files = ["gilt.json", "contracts.json", "src/main.gilt"]
        if name == "catalog":
            files.extend(["results.json", "search.gilt", "search.contracts.json"])
        starters[name] = {file: (root / file).read_text() for file in files}
    return json.dumps(starters, ensure_ascii=False, indent=2) + "\n"


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--write-guide", action="store_true")
    args = parser.parse_args()
    try:
        data = json.loads(INVENTORY.read_text())
        response = RESPONSE.read_text()
        if args.write_guide:
            response = render_guidance(response)
        check(data, response)
        guide = GUIDE.read_text()
        starters = ROOT / "bootstrap/application-starters.json"
        if args.write_guide:
            RESPONSE.write_text(response)
            GUIDE.write_text(render_guide(data))
            starters.write_text(render_starters())
        else:
            check_guide(data, guide)
            if starters.read_text() != render_starters():
                raise ValueError("stale application starters: review the examples and run with --write-guide")
    except (OSError, KeyError, TypeError, ValueError) as error:
        raise SystemExit(f"trial capabilities: {error}") from error


if __name__ == "__main__":
    main()
