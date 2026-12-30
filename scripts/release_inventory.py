import argparse
import hashlib
from itertools import product
import json
from pathlib import Path
import subprocess

import compare_installed
from compiler_version import reference_version
import installed_coverage


ROOT = Path(__file__).resolve().parents[1]
SOURCE_REVISION = "00c98953767549dbf133ae5fb34121e8273cddfd"
SOURCE_PATHS = ("src", "skills/gilt/SKILL.md", "Cargo.toml", "Cargo.lock", "build.rs",
                "vendor", "bootstrap/elf.gilt", "bootstrap/precedence.in", "bootstrap/scan.in",
                "docs/language.md", "VERSION")
PINNED_CHECKS = "86877f023ec3539d386892931726cd368c10984830623e30f155cbffdb3b805b"
WEB = (
    "Build release_integers.gilt. Call signed and unsigned identities with Number through 32 bits and BigInt "
    "at 64 bits. Use release_integers.mjs for every byte, limits, wrong types and out-of-range values."
)
JSON = (
    "Use the reviewed hit schema with id: u64 and active: bool. Require runtime_only_json [hit], "
    "decode id \"9007199254740993\" exactly, encode active before id and reject an extra key."
)


def views(commands, reject):
    for pin, modular, stream in product(("", " --pin-dependencies"), ("", " --modular"), ("", " --json")):
        name = f"baseline FILE --out FILE --view FILE{pin}{modular}{stream}"
        commands[name] = (
            "Prove byte identity through a helper and snapshot a hit decoder. Require exit 0, "
            "contracts matching the scalar snapshot and json_schemas with id: u64 and active: bool. "
            + ("Check helper dependency pins. " if pin else "Expect no dependency pins. ")
            + ("Check modular calls. " if modular else "Check inline proof. ")
            + ("Parse one passed JSON proof." if stream else "Check human proof and test counts.")
        )
    reject.update({
        "baseline repeated --view": "Pass two views. Expect duplicate option `--view`.",
        "baseline missing --view path": "End with --view. Expect option requires a path.",
        "baseline --view without --out": "Supply a valid view. Expect baseline requires --out.",
        "baseline --view existing output": "Use a sentinel snapshot. Require unchanged bytes.",
        "baseline --view failed proof": "Replace identity with zero. Require a nonzero witness.",
        "prove --view": "Pass a valid view to prove. Expect unknown or duplicate option `--view`.",
        "build repeated --view": "Pass two views. Expect invalid or repeated --view.",
        "build missing --view path": "End with --view. Expect a missing value diagnostic.",
        "native JSON without reviewed schemas": "Use scalar contracts with C sharedlib --view. "
            "Expect native JSON requires a baseline created with --view.",
        "native non-JSON view": "Add a form to a native C JSON view. Require a JSON-only diagnostic.",
    })
    for suffix in ("", " --json"):
        reject["baseline --view invalid schema" + suffix] = (
            "Duplicate a field in hit. Require the view filename and offending field span in "
            + ("the failed JSON report." if suffix else "the human diagnostic.")
        )
    commands["build FILE --target native --emit sharedlib --backend c --view FILE"] = (
        "Link a C client with program.h and libprogram.so. Check borrowed input, unchanged output "
        "on failure and release both allocations. " + JSON
    )
    commands["build FILE --target web --view FILE"] = "Import hit from program.mjs. " + JSON
    for route in ("web", "native sharedlib c"):
        reject[f"{route} missing reviewed --view"] = (
            "Omit --view under a web baseline. Expect contract-changed and a request for --view."
        )
        reject[f"{route} changed --view schema"] = (
            "Keep the baseline fixed. Change hit.id from u64 to u8, then increase page.rows "
            "from list(3) to list(4) separately. Expect contract-changed at hit.id.type and page.rows.limit."
        )
    for binding in ("json", "string", "form"):
        reject[f"web and wasm --view with {binding}"] = (
            f"Add wasm to a valid web {binding} view. Require a web-only diagnostic at the binding."
        )


def reviews(commands, reject):
    for mode, backend in product(("", " --verify", " --verify --baseline FILE"),
                                 ("", " --backend c", " --backend direct")):
        name = f"runtime FILE --review FILE --out DIR{mode}{backend}"
        commands[name] = (
            "Use a trusted build.json for the same compiler and program { assert(1); }. "
            "Require exit 0, review_sha256 of its exact bytes, executable exit 0 and "
            + ("direct" if "direct" in backend else "C") + " backend. Expect "
            + ("inductive-source-proof" if mode else "runtime-checks-only and null source_proof")
            + (" and the reviewed source digest." if "--baseline" in mode else " and null baseline_sha256.")
        )
    reject.update({
        "runtime repeated --review": "Supply two reviews. Expect unexpected runtime option --review.",
        "runtime missing --review path": "End with --review. Require 'expected a value for --review'.",
        "runtime invalid review": "Truncate the trusted JSON. Require a parse error.",
        "runtime --review --baseline without --verify": "Supply --out. Expect --baseline requires --verify.",
    })
    for case in ("without --out", "--verify without --out", "--emit module", "--emit sharedlib"):
        reject["runtime --review " + case] = (
            "Use a matching review and supply --out for emit modes. Expect --review requires a native executable build."
        )
    for field in ("source_sha256", "imports", "required_services", "io_limits", "evidence_kind",
                  "baseline_sha256", "compiler_sha256", "artifacts[0].backend", "artifacts[0].abi"):
        diagnostic = ("requires the reviewed compiler, backend and ABI"
                      if field.startswith(("compiler", "artifacts")) else f"mismatch in {field}")
        reject[f"runtime review mismatch in {field}"] = (
            "Use a passing C file reader review or a verified assertion for baseline_sha256. "
            f"Change only {field} in a copy. Require runtime review {diagnostic}."
        )


def services(commands, reject):
    commands["runtime --verify with std.v1.output"] = (
        "Verify output.write(40+2) against a separate identical baseline. Check std.v1.output in imports. "
        "Replace it with legacy write and remove the import. Expect contract-changed."
    )
    reject["runtime output without import"] = (
        "Call output.print(7) without its import. Require a diagnostic naming import std.v1.output."
    )
    for service, check in {
        "output": "Print ready. Require ready plus newline and stdout access. Repeat on direct without io_limits.",
        "stream": "Require stdin, stdout and stderr. Copy three bytes including NUL to stdout and "
            "stream.write_error(data,0,3). Check both streams byte for byte and both counts of 3.",
        "file": "Require file_read, file_create and file_replace. Use file.read(1,data,4) on four bytes. "
            "Check count 4 and size_limit for five. Use file.create(2,data,4) twice. Require exists on "
            "the second call and unchanged bytes. Use file.replace(2,data,3) and check only the first "
            "three bytes remain. Require missing for replacement of an absent file.",
        "clock": "Require clock. Read monotonic time twice. Check nondecreasing values and zero after expiry.",
        "http": "Require clock and http. GET three bytes from loopback. Check count 3 and size_limit at two.",
    }.items():
        module = "std.v1." + service
        commands[f"runtime FILE --backend c with {module}"] = (
            f"Require {module} in imports. Check C limits of 2 handles, 1 allocation, "
            "1 transfer and 18446744073709551615 pending bytes. Check required_services. " + check
        )
        for route in ("runtime --backend direct", "runtime --emit module", "runtime --emit sharedlib",
                      "build --target web"):
            helper = service == "output" and "direct" in route
            reject[f"{route} with {module}" + (" in helper" if helper else "")] = (
                f"Call {module} from a valid native program. Require runtime-target at "
                "the unsupported service and guidance to use native C."
            )
        if service != "output":
            reject[f"runtime --verify with {module}"] = (
                f"Verify a program using {module}. Expect runtime-proof and no successful proof."
            )
    for route in ("--backend direct", "--emit module", "--emit sharedlib", "--verify"):
        error = ("runtime-proof" if route == "--verify" else
                 "runtime-target at the first list operation with 'cannot exchange nested lists'")
        reject[f"runtime {route} with nested lists"] = (
            "Use examples/inventory-lists.gilt and a fresh --out. Exercise read_lists and write_lists "
            f"as the first operation separately. Require exit 1 and {error}."
        )
    for emit in ("module", "sharedlib"):
        types = ["f32", "f64", "string"]
        if emit == "sharedlib":
            types.extend(("i8", "i16", "i32", "i64", "u16", "u32"))
        for ty in types:
            reject[f"runtime --emit {emit} with {ty}"] = (
                f"Export a contract-free {ty} identity. Require unsupported at the first {ty}."
            )
    reject["runtime --emit sharedlib with conversion"] = (
        "Export convert<u64>(x) for u8 x. Expect unsupported at the conversion."
    )


def invalid_sources(reject):
    source = ('Write UTF-8 `fn f() -> string {\\n  "λ` with a literal newline in bad.gilt. '
              "Append byte FF, then repeat with truncated F0 9F instead. Require exit 1 and "
              "syntax: invalid UTF-8 in source. ")
    human = "Check stdout for error[syntax], bad.gilt:2:5 and a caret after λ."
    machine = "Check one JSON report on stdout with byte spans [24,25) and [24,26) respectively. "
    proof = "Require failed, source_sha256 of all raw bytes and solver_queries 0."
    change = "Supply --baseline and --out. Require failed, the actual base_sha256 and empty proofs."
    for route, check in {
        "prove": proof,
        "baseline": "Supply --out. " + proof,
        "chunk base": change,
        "chunk candidate": change,
        "merge base": change,
        "contract-quality": "Require incomplete and empty functions.",
        "contract-compare old": "Use --function f. Require incomplete with revision old and diagnostic.",
        "contract-compare new": "Use --function f. Require incomplete with revision new and diagnostic.",
        "contract-alternatives review": "Pass valid --examples. Require invalid with diagnostic source review.",
        "contract-alternatives examples": "Pass bad.gilt to --examples. Require invalid with diagnostic source examples.",
        "samples": "Require failed and evidence_kind examples-only.",
        **dict.fromkeys(("check", "test", "lint", "bench"), "Require failed."),
    }.items():
        name = f"{route} invalid UTF-8"
        reject[name] = source + "Use valid remaining inputs and required options. " + human
        reject[name + " --json"] = source + machine + check
    for route in ("runtime --out DIR", "runtime --verify --baseline bad.gilt", "fmt --check"):
        reject[f"{route} invalid UTF-8"] = source + human
    for route, check in {
        "audit": "Require failed and empty checked, skipped and hints.",
        "native-check --out DIR": "Require failed with diagnostics.",
        "build --baseline FILE --target wasm --out DIR": proof,
        "preview --function f --baseline FILE --expect stale --body true --json": "Check diagnostics.",
        "obligation --function f --baseline FILE --generate FILE --json": "Check diagnostic.",
        "validate-translation bad.gilt app": "Check diagnostics before opening app.",
    }.items():
        reject[f"{route} invalid UTF-8"] = source + machine + check


def expectation(change, observation):
    return {"change": change, "observation": observation,
            "stages": {"c": "untested", "direct": "untested"}}


def git(*args):
    return subprocess.check_output(["git", *args], cwd=ROOT)


def checkout_sources():
    revision = git("rev-parse", "HEAD").decode().strip()
    if git("status", "--porcelain", "--untracked-files=all", "--", *SOURCE_PATHS):
        raise ValueError("production sources differ from the committed checkout")
    return revision, git("ls-tree", revision, *SOURCE_PATHS)


def source_identity():
    revision, tree = checkout_sources()
    if tree != git("ls-tree", SOURCE_REVISION, *SOURCE_PATHS):
        raise ValueError(f"production sources differ from {SOURCE_REVISION}")
    return {"revision": revision, "source_revision": SOURCE_REVISION,
            "source_sha256": hashlib.sha256(tree).hexdigest()}


def trial_source_identity():
    revision, tree = checkout_sources()
    if len(tree.splitlines()) != len(SOURCE_PATHS):
        raise ValueError("missing committed trial source inputs")
    for name in ("VERSION", "Cargo.toml", "Cargo.lock"):
        path = ROOT / name
        if path.is_symlink() or path.read_bytes() != git("show", f"{revision}:{name}"):
            raise ValueError(f"{name} differs from the committed trial input")
    return {"revision": revision, "compiler_version": reference_version(ROOT),
            "source_sha256": hashlib.sha256(tree).hexdigest()}


def expectations():
    tasks = installed_coverage.follow_up()
    pinned = compare_installed.inventory()
    checks = {}
    for group in ("production", "targets", "rejections"):
        if tasks[group].keys() != pinned[group].keys():
            raise ValueError(f"missing pinned coverage in {group}")
        checks[group] = {
            entry: installed_coverage.check_for(group, entry, task)
            for entry, task in tasks[group].items()
        }
    if hashlib.sha256(json.dumps(checks, sort_keys=True).encode()).hexdigest() != PINNED_CHECKS:
        raise ValueError("pinned observations changed")
    rows = {group: {name: expectation("unchanged", check) for name, check in entries.items()}
            for group, entries in checks.items()}
    revised = {
        "skills": "Compare stdout byte for byte with the release skills/gilt/SKILL.md. Require exit 0.",
        "build FILE --target TARGET": "Select web only. " + WEB,
        "build FILE --target TARGET ...": "Select native and web for byte identity. Check all 256 native "
            "and Number results and reject BigInt byte inputs. Use release_integers.mjs --byte.",
        "build FILE --view FILE": "Attach a scalar web view. Check its function binding and view digest.",
        "runtime FILE --emit sharedlib": "Export a pair of bytes without contracts. Link a C client, "
            "require ABI 2 and declaration order in two uint64_t words. Reject a short output buffer.",
        "runtime FILE --emit module": "Export a pair of bytes without contracts. Check gilt-js-v2 named "
            "fields, gilt-wasm-v1 flat results in declaration order and null source_proof.",
        "build --list-targets": "Check the complete Linux x86-64 target matrix including native sharedlib "
            "c with gcc and llvm with clang. Hide each tool separately and expect missing. Require no files.",
    }
    for entry in ("(no arguments)", "--help", "help"):
        revised[entry] = (
            "Require exit 0, empty stderr and identical general help for all three forms. "
            "Check baseline --out <new-file> [--view FILE], build [--view FILE], "
            "runtime [--review <trusted-build.json>], native C file access and web JSON guidance."
        )
    for entry, observation in revised.items():
        if entry not in rows["production"]:
            raise ValueError(f"unknown pinned command: {entry}")
        rows["production"][entry] = expectation("revised", observation)
    rows["targets"]["wasm module wasm"] = expectation("revised", (
        "Build release_integers.gilt. Check the Wasm module format and all 256 byte identities. "
        "Call i8/u8/i16/u16/i32/u32 as i32 and i64/u64 as i64. "
        "Check each minimum, zero and maximum. Read signed results directly, u32 with >>> 0 and "
        "u64 with BigInt.asUintN(64, value). Require a trap one below and above each 8/16-bit range. "
        "Check arity and reject noninteger Number or wrong types in the host before coercion. "
        "Reject external u32 -1 and 4294967296 and require BigInt in range for 64 bits."
    ))
    rows["targets"]["native sharedlib direct"] = expectation("revised", (
        "Link a C caller and check all 256 byte identities. For Option<i8> identity require "
        "GILT_V1_OK for None with payload 0 and "
        "Some(-128), Some(-1), Some(0), Some(127) with sign extension to 64 bits. Compare returned "
        "tags and payloads. Require GILT_V1_INVALID_ARGUMENT and unchanged output for Some with raw "
        "payload 128, 255 or sign-extended -129, None with payload 1 and tag 2. For Result<i8, u8> "
        "accept UINT64_MAX only for Ok(-1) and 255 only for Err(255). Reject the swapped payloads "
        "without writing. Repeat a valid call after each failure."
    ))
    rows["rejections"]["unsupported symbolic domain"] = expectation("revised", (
        "Prove fn reading(x: f64) -> i16 { convert<i16>(x) }. Require nonzero exit, unsupported "
        "at convert<i16>(x) and guidance that floating-point conversion supports only i8 or u8."
    ))
    rows["targets"]["web module javascript"] = expectation("revised", WEB)
    rows["targets"]["native sharedlib c"] = expectation("revised", (
        "Link program.h and libprogram.so with a C client. Call gilt_c_v1_identity on all 256 bytes. "
        "Require status 0 and identical output. Expect status 1 for a null output pointer."
    ))
    rows["targets"]["native sharedlib llvm"] = expectation("new", (
        "Build Option<u8> identity with clang. Link program.h and libprogram.so. Check ABI 1, "
        "None and all 256 Some payloads. Reject tag 2 without changing the output."
    ))
    commands = {
        "build FILE --target wasm (record)": "Export a record with byte fields x and y. "
            "Return them in reverse order. Require Wasm results [255, 7] for input [7, 255].",
    }
    reject = {
        "prove invalid tagged payload": "Prove fn bad() -> Option<string> { None }. Require a type "
            "error for the string payload before any solver query.",
        "build native and web with u32": "Build u32 identity for both targets together. "
            "Require unsupported at u32. Confirm both single-target builds accept it separately.",
        "native sharedlib c tagged value": "Use Option<u8> identity without a view. Require scalar parameters and results.",
        "native executable string": "Build string identity for native C. Require unsupported at string.",
        "build --target wasm with .vts": "Use valid .vts and its web baseline. Expect wasm requires scalar gilt source.",
        "native sharedlib llvm scalar": "Export plain byte identity. Expect a tagged identity diagnostic.",
        "native sharedlib llvm missing clang": "Hide clang only. Expect native llvm: missing clang.",
    }
    restrictions = []
    for route in ("native exe", "native sharedlib direct", "native sharedlib llvm", "wasm", "web .vts"):
        entry = "build --view with " + route
        restrictions.append(entry)
        reject[entry] = "Supply a view. Expect --view requires a scalar web build or native C shared library."
    rows["rejections"]["--view without scalar web"] = {"change": "superseded", "replacements": restrictions}
    rows["rejections"]["Wasm non-scalar source"] = {
        "change": "superseded", "replacements": [
            "build FILE --target wasm (record)", "build --target wasm with .vts"]}
    for target in ("native C", "web", "wasm"):
        commands[f"{target} checked conversions"] = (
            "Build guarded convert<u8>(x) for i64 x, returning 0 outside 0..255. Check -1, 0, 255, "
            "256 and both i64 limits. Widen i8 to i64 at -128 and 127 and u32 to u64 at 4294967295. "
            "Check the exact mathematical values."
        )
        reject[f"{target} unchecked narrowing"] = (
            "Remove the guard under the same contracts. Require conversion-range at convert<u8>(x) "
            "with an i64 witness below 0 or above 255."
        )
    views(commands, reject)
    reviews(commands, reject)
    services(commands, reject)
    invalid_sources(reject)
    for group, additions in (("production", commands), ("rejections", reject)):
        for entry, observation in additions.items():
            if entry in rows[group]:
                raise ValueError(f"duplicate {group}: {entry}")
            if group == "rejections":
                observation += " Require nonzero exit and no publication."
            rows[group][entry] = expectation("new", observation)
    return rows


def inventory():
    rows = expectations()
    return {"schema_version": 1, "decision": "NO SWITCH", "pinned_revision": compare_installed.REVISION,
            **source_identity(), "rows": rows}


def validate(report):
    expected = inventory()
    if not isinstance(report, dict) or report.keys() != expected.keys():
        raise ValueError("invalid release inventory fields")
    for field in expected.keys() - {"rows"}:
        if json.dumps(report[field]) != json.dumps(expected[field]):
            raise ValueError(f"incorrect {field}")
    rows = report["rows"]
    if not isinstance(rows, dict) or rows.keys() != expected["rows"].keys():
        raise ValueError("invalid inventory groups")
    for group, entries in expected["rows"].items():
        if not isinstance(rows[group], dict) or rows[group].keys() != entries.keys():
            raise ValueError(f"incomplete or unexpected {group} coverage")
        for name, row in entries.items():
            if rows[group][name] != row:
                raise ValueError(f"stale expectation or stage status for {group}: {name}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description="List or check release expectations. NO SWITCH.")
    parser.add_argument("--check", type=Path, help="validate a saved inventory for this checkout")
    args = parser.parse_args()
    try:
        if args.check:
            validate(json.loads(args.check.read_text()))
            print("Inventory matches. NO SWITCH.")
        else:
            print(json.dumps(inventory(), indent=2, sort_keys=True))
    except (ValueError, OSError, subprocess.CalledProcessError) as error:
        parser.error(str(error))
