import argparse
import ast
from collections import Counter
from copy import deepcopy
import hashlib
import json
from pathlib import Path
import re
import subprocess
import sys
import tomllib

import installed_coverage
import release_inventory


BASELINE = "01000adfe60274ef00c1a3abb8ef18192904fbb9"
ROOT = Path(__file__).resolve().parents[1]


def capability(rust, replacement, check, *files, status="open"):
    return dict(rust=rust, replacement=replacement, check=check, files=list(files), status=status)


DEPENDENCIES = {
    "compiler": capability("gilt (Cargo)", "C-seeded gilt driver",
                           "Run file and project cases against the command observations, including failures.",
                           "src/main.rs", "scripts/check_reference.py", "scripts/check_support.py"),
    "standalone": capability("none", "retain the C seed and both rebuild routes",
                             "Rebuild offline, relocate and check outputs after deleting the first stage.",
                             "scripts/test_bootstrap_cycle.py", status="retain"),
    "packages": capability("none", "retain the standalone package and docs commands",
                           "Reject unapproved or repeated publication. Check pinned consumers at 30 and 31.",
                           "scripts/package_release_cases.py", status="retain"),
    "applications": capability("none", "retain native, browser and server application builds",
                               "Replay button events and compare state, DOM and live catalog replies.",
                               "scripts/test_self_host.py", "tests/applications/desktop.py",
                               "tests/applications/verify.py", "tests/catalog-server.mjs",
                               "tests/live-catalog-server.mjs", status="retain"),
    "language": capability("gilt syntax and engine", "self-hosted parser, formatter and interpreter",
                           "Check record updates, enum exhaustiveness, aliases, inferred widths and conversion limits.",
                           "tests/records.rs", "tests/enums.rs", "tests/integer_conversions.rs", "tests/tagged.rs"),
    "verification": capability("gilt symbolic and translation engines", "self-hosted proofs and replay",
                               "Reject a changed promise, stale certificate, wrong artifact and solver timeout.",
                               "tests/modular.rs", "tests/translation.rs", "tests/transfer_release.rs"),
    "editor": capability("gilt lsp, editor feature and Tree-sitter bindings", "self-hosted stdio LSP",
                         "Edit an incomplete contract, rename a symbol, format and repair. Check ranges and replies.",
                         "src/lsp/recovery.rs", "tests/navigation.rs", "tests/editor_verification.rs"),
    "browser": capability("gilt-web and web emitter", "self-hosted browser compiler and JavaScript bindings",
                          "Run Node clients against exact record layouts, integer limits and malformed bindings.",
                          "src/bin/gilt-web.rs", "tests/web.rs", "tests/web_records.rs", "tests/views.rs",
                          "examples/browser-search/check-pair.mjs", "tests/search-lifecycle.mjs"),
    "bindings": capability("gilt C, Wasm and JavaScript bindings", "self-hosted multi-target builds",
                           "Run the same readings through C, Python and browser clients. Check fields and errors.",
                           "tests/labeled_sensor.rs", "examples/labeled-sensor/sensor.c",
                           "examples/labeled-sensor/sensor.mjs", "tests/reading.py", "examples/reading/adapter.c",
                           "examples/reading/browser.mjs", "tests/native_strings.c", "tests/native_floats.c",
                           "tests/shared_lists.mjs", "tests/shared_record.c"),
    "wasm": capability("gilt Wasm emitter", "self-hosted Wasm modules",
                       "Check signed results, byte traps and string ownership in the host.",
                       "tests/wasm.rs", "tests/wasm_strings.rs"),
    "local-packages": capability("gilt runtime package resolver", "self-hosted local imports and C adapter",
                                 "Check diamond imports, source locations, borrowed ranges and incompatible pins.",
                                 "tests/local_packages.rs", "tests/native_library.rs"),
    "store": capability("gilt runtime store", "self-hosted C runtime store",
                        "Replay exact sealed memory file ranges. Failed appends preserve the prefix and owner.",
                        "tests/runtime_store.rs"),
    "tcp": capability("gilt runtime TCP", "self-hosted C socket runtime",
                      "Check loopback bytes, short writes, sendfile fallback, deadlines and handle cleanup.",
                      "tests/runtime_tcp.rs"),
    "pixelflut": capability("gilt native package builds", "self-hosted PNG and Pixelflut builds",
                            "Compare straight RGBA and exact loopback commands. Reject corrupt PNG before connect.",
                            "tests/png.rs", "tests/pixelflut.rs", "tests/png_fixture.py",
                            "tests/pixelflut_client.py", "packages/png/adapter.c", "packages/pixelflut/src/frame.gilt"),
    "linux-x86_64": capability("gilt native C, direct and LLVM", "self-hosted Linux x86-64 backends",
                               "Execute binaries and link object, static and shared C clients. Check ABI and traps.",
                               "tests/object.rs", "tests/staticlib.rs", "tests/sharedlib.rs", "tests/llvm.rs"),
    "linux-arm64": capability("gilt direct", "self-hosted Linux ARM64 emitter",
                              "Run byte arithmetic and link object and shared clients on native ARM64.",
                              "tests/linux_arm64.rs", "tests/arm64_library.rs", ".github/workflows/linux-arm64.yml"),
    "macos-arm64": capability("gilt direct and LLVM", "self-hosted Apple silicon backends",
                              "Run byte inversion and call the exported dylib flag on Apple silicon.",
                              ".github/workflows/macos-arm64.yml", ".github/workflows/macos-dylib.yml",
                              "tests/macos_arm64.sh", "tests/macos_dylib.sh", "tests/macos_dylib/client.c"),
    "macos-x86_64": capability("gilt direct", "self-hosted Intel Mach-O emitter",
                               "Run byte inversion on Intel macOS and compare with 255 minus the input.",
                               ".github/workflows/macos-x86_64.yml", "tests/macos_x86_64.rs", "tests/macos_x86_64.py"),
    "windows-arm64": capability("gilt direct", "self-hosted ARM64 PE emitter",
                                "Run the console fixtures on Windows ARM64 and check their output and PE machine.",
                                ".github/workflows/windows-arm64.yml", "tests/windows_arm64.rs"),
    "windows-x86_64": capability("gilt direct and LLVM", "self-hosted x64 PE and DLL backends",
                                 "Run echo and link a Windows x64 DLL client. Inspect imports and exports.",
                                 ".github/workflows/windows-x86-64.yml", ".github/workflows/windows-dll.yml",
                                 "tests/windows_dll/client.c"),
    "version": capability("Cargo package and lock versions", "VERSION",
                          "Compare installed and rebuilt --version output with VERSION. Reject conflicts.",
                          "scripts/test_compiler_version.py"),
    "distribution": capability("Cargo release build, rustc sysroot and vendoring", "C-seeded offline packages",
                               "Rebuild from matching source, compare bytes and reject changed notices or inputs.",
                               ".github/workflows/package.yml", "scripts/test_stage_source.py",
                               "scripts/test_package_trial.py", "scripts/test_linux_notices.py"),
    "reference": capability("Cargo tests, editor tests and rustc", "independent regressions in full discovery",
                            "Account for every frozen case including ignored tests and reject silent skips.",
                            ".github/workflows/reference.yml", "scripts/test_reference_suite.py",
                            "scripts/test_dev.py"),
    "research": capability("Rust competitors and historical reference paths", "preserve historical replay",
                           "Keep experiment inputs separate from release and parity results.",
                           "scripts/test_application_kernel.py", status="historical"),
}

SCRIPTS = {
    "reference": """check_reference_version doctor full_suite reference_suite suite test_dev
                    test_reference_suite test_reference_workflow test_self_host test_suite_qualification
                    test_suite_standalone retirement_inventory test_retirement_inventory retirement_windows""",
    "version": "compiler_version test_compiler_version",
    "browser": "browser_search_demo replay_browser_bindings compare_roc_search frontend_search_matrix",
    "distribution": """linux_manifest linux_notices release_inventory stage_source test_linux_manifest
                       test_linux_notices test_package_workflow test_release_inventory test_stage_source trial_review""",
    "compiler": "chunk_demo edit_cycles modular_benchmark prove_demo storage_demo",
    "research": """accounts_kernel agent_trials aileron_hard_bench aileron_roc_bench application_calibration
                   application_kernel author_replay benchmark_application_store browser_value_trials
                   build_application_engine calibration chains_kernel compact_preflight compact_stage_profile
                   compact_trials comparison_extension finance_author frame_benchmark ledger_experiment
                   native_transfer_trials pending_kernel search_author validate_application_store""",
}
PATHS = {f"scripts/{name}.py": group for group, names in SCRIPTS.items() for name in names.split()}
PATHS.update({
    "Cargo.toml": "compiler", "Cargo.lock": "compiler", "build.rs": "editor",
    "scripts/package-linux.sh": "distribution", "scripts/test-linux-manifest.sh": "distribution",
    ".github/workflows/ci.yml": "standalone",
    "examples/calibration_eval.rs": "research",
})
for group, row in DEPENDENCIES.items():
    for path in row["files"]:
        if path.startswith(".github/"):
            PATHS[path] = group

RUST = re.compile(rb"\b(cargo|rustc|rustup|Cargo\.toml|Cargo\.lock|target/(debug|release)|GILT_REFERENCE)\b")


def classify(root, paths):
    dependencies = {}
    for name in paths:
        if not name:
            continue
        path = root / name
        if name.endswith(".rs") or path.name in ("Cargo.toml", "Cargo.lock", "rust-toolchain.toml"):
            group = PATHS.get(name)
            if name.startswith("src/"):
                group = ("editor" if name.startswith("src/lsp") else
                         "browser" if name.startswith(("src/bin/gilt-web.", "src/web")) else "compiler")
            elif name.startswith("tests/"):
                group = "reference"
            elif name.startswith("examples/verus/"):
                group = "research"
        else:
            with path.open("rb") as source:
                prefix = source.read(2)
                if (prefix != b"#!" and path.suffix not in (
                        ".py", ".sh", ".bash", ".ps1", ".yml", ".yaml", ".js", ".ts", ".mjs",
                        ".toml", ".cmd", ".bat") and path.name not in ("Makefile", "dev", "gilt")
                        and not name.endswith((".yml.in", ".yaml.in"))):
                    continue
                if not RUST.search(prefix + source.read()):
                    continue
            group = PATHS.get(name)
        if name.startswith("evidence/"):
            group = "research"
        if group not in DEPENDENCIES:
            raise ValueError(f"unclassified Rust dependency: {name}")
        dependencies[name] = group
    return dependencies


def crates(root):
    manifest = tomllib.loads((root / "Cargo.toml").read_text())
    packages = tomllib.loads((root / "Cargo.lock").read_text())["package"]
    locked = {package["name"] for package in packages}
    for section in (manifest, *manifest.get("target", {}).values()):
        for key in ("dependencies", "dev-dependencies", "build-dependencies"):
            for name in section.get(key, {}):
                if name not in locked:
                    raise ValueError(f"unclassified Rust dependency: {name}")
    return {name: "editor" if name in ("tree-sitter", "tree-sitter-language", "cc") else "compiler"
            for name in locked}


def commands():
    rows = release_inventory.expectations()
    result = {}
    for group, entries in rows.items():
        result[group] = {}
        for name, row in entries.items():
            if "replacements" in row:
                continue
            tool = name.split()[0]
            dependency = {"lsp": "editor", "web": "browser", "native": "linux-x86_64",
                          "prove": "verification", "baseline": "verification",
                          "validate-translation": "verification", "obligation": "verification"}.get(tool, tool)
            if dependency not in DEPENDENCIES or tool == "store":
                dependency = "compiler"
            result[group][name] = dict(dependency=dependency, check=row["observation"])
    result["standalone"] = {
        name: dict(dependency="packages" if name.startswith(("package ", "docs ")) else "standalone",
                   check=installed_coverage.check_for("standalone", name, task))
        for name, task in installed_coverage.follow_up()["standalone"].items()
    }
    del result["rejections"]["unsupported exhaustive domain"]
    result["production"]["check Option<u8> identity"] = dict(
        dependency="verification", check="Require all 257 inputs: None and Some(0) through Some(255).")
    result["production"]["check FILE --json (domains)"]["check"] = (
        "Check ordered byte pairs and Boolean negation with counts 32896 and 2, vacuity, "
        "limits for 131072 inputs and u64, and all 257 Option<u8> inputs.")
    for service in ("store", "tcp"):
        result["production"][f"runtime FILE --backend c with std.v1.{service}"] = dict(
            dependency=service, check=DEPENDENCIES[service]["check"])
        result["rejections"][f"runtime unsupported std.v1.{service} modes"] = dict(
            dependency=service, check="Reject direct, verified, traced and module builds before publication.")
    result["production"]["runtime FILE --check"] = dict(
        dependency="local-packages", check="Resolve local package imports without publishing a binary.")
    for name, check in {
        "init DIR --app counter|checklist|catalog": "Create each starter and check the initial state.",
        "replay PROJECT [BUTTON ...]": "Replay two increments. Require JSONL frames for 0, 1 and 2.",
        "build PROJECT --target native --out DIR": "Run the native counter and check that increment changes 0 to 1.",
        "build PROJECT --target web --out DIR": "Mount the checklist and check updates after each click.",
        "build PROJECT --target server --out DIR": "Query the catalog for Tokyo and a missing city.",
    }.items():
        result["standalone"][name] = dict(dependency="applications", check=check)
    return result


ADDITIONAL_CHECKS = {
    "tests/executable_contracts.rs": {
        "omitted_bodies_survive_formatting_and_explicit_replacement": "required",
        "omitted_bodies_require_a_definition": "required",
        "execution_bounds_and_other_clauses_still_apply": "ignored",
    },
    "tests/preview.rs": {"derived_body_is_not_an_editable_range": "required"},
    "scripts/test_self_host.py": {
        "test_executable_contracts": "required",
        "test_executable_contract_targets": "requires Wasm tools",
        "test_native_backend_refusals": "requires Linux x86-64",
        "test_native_c_sharedlib": "requires Linux x86-64",
        "test_native_llvm_sharedlib": "requires Linux x86-64 and Clang",
        "test_native_llvm_executable": "requires Linux x86-64 and Clang",
        "test_linux_llvm_scalar_calls": "requires Linux x86-64 and Clang",
        "test_linux_c_scalar_calls": "requires Linux x86-64",
        "test_linux_llvm_tagged_matches": "requires Linux x86-64 and Clang",
        "test_versioned_build": "required",
        "test_versioned_build_replay": "required",
        "test_versioned_protected_build": "required",
        "test_versioned_protected_review": "required",
        "test_versioned_protected_dependencies": "required",
        "test_versioned_pinned_review": "required",
        "test_pinned_file_review": "required",
        "test_named_exhaustive_inputs": "required",
        "test_exhaustive_optional_bool_identity": "required",
        "test_exhaustive_result_bool_identity": "required",
        "test_exhaustive_composite_domains": "required",
        "test_exhaustive_result_order": "required",
        "test_exhaustive_decimal_witnesses": "required",
        "test_exhaustive_result_limit": "required",
        "test_exhaustive_unbounded_string": "required",
        "test_named_exhaustive_callee_precondition": "required",
        "test_named_modular_contracts": "required",
        "test_modular_blocked_callers": "required",
        "test_scalar_modular_blocked_callers": "required",
        "test_modular_unverified_dependencies": "required",
        "test_named_modular_witnesses": "required",
        "test_named_modular_admission": "required",
        "test_named_modular_model_must_replay": "required",
        "test_versioned_pinned_bindings": "required",
        "test_versioned_pinned_constructor": "required",
        "test_versioned_pinned_integer_types": "required",
        "test_versioned_pinned_cycle": "required",
        "test_versioned_pinned_induction": "required",
        "test_versioned_protected_induction": "required",
        "test_versioned_compatible_review": "required",
        "test_versioned_symbolic_scope": "required",
        "test_versioned_proof_incomplete": "required",
        "test_versioned_exhaustive_scope": "required",
        "test_versioned_examples": "required",
        "test_windows_console": "requires llvm-readobj",
        "test_windows_console_instructions": "requires Clang and llvm-objcopy",
        "test_windows_dll": "requires Clang, lld-link and llvm-readobj",
        "test_windows_refusals": "required",
        "test_windows_project": "required",
        "test_cross_build_expression_locations": "required",
        "test_truncated_link_products": "requires Clang and both cross-linkers",
        "test_macos_targets": "required",
        "test_stage_compacts_long_variable_names": "required",
        "test_macos_project": "requires macOS cross tools",
        "test_macos_direct_executables": "requires macOS cross tools",
        "test_macos_llvm_dylib": "requires macOS cross tools",
        "test_linux_arm64_executable": "required",
        "test_linux_arm64_instructions": "requires Clang",
        "test_linux_arm64_object": "required",
        "test_linux_arm64_code_only_object": "required",
        "test_linux_arm64_staticlib_diagnostic": "required",
        "test_linux_arm64_sharedlib": "required",
        "test_linux_arm64_refusals": "required",
        "test_linux_arm64_project": "required",
    },
}


LINUX_X86 = "platform.machine() == 'x86_64' and sys.platform == 'linux'"
CHECK_DECORATORS = {
    "requires Clang and both cross-linkers": [
        "unittest.skipUnless(all(map(shutil.which, ('clang', 'ld64.lld', 'lld-link'))), "
        "'requires Clang and both cross-linkers')"
    ],
    "requires Clang": ["unittest.skipUnless(shutil.which('clang'), 'requires Clang')"],
    "requires Clang and llvm-objcopy": [
        "unittest.skipUnless(shutil.which('clang') and shutil.which('llvm-objcopy'), 'requires Clang and llvm-objcopy')"
    ],
    "requires llvm-readobj": ["unittest.skipUnless(shutil.which('llvm-readobj'), 'requires llvm-readobj')"],
    "requires Clang, lld-link and llvm-readobj": [
        "unittest.skipUnless(all((shutil.which(tool) for tool in ('clang', 'lld-link', 'llvm-readobj'))), "
        "'requires Clang, lld-link and llvm-readobj')"
    ],
    "requires macOS cross tools": [
        "unittest.skipUnless(all(map(shutil.which, MAC_TOOLS)), 'requires macOS cross tools')"
    ],
    "required": [],
    "requires Wasm tools": ["unittest.skipIf(MISSING, 'requires Wasm tools')"],
    "requires Linux x86-64": [f"unittest.skipUnless({LINUX_X86}, 'requires Linux x86-64')"],
    "requires Linux x86-64 and Clang": [
        f"unittest.skipUnless({LINUX_X86} and shutil.which('clang'), 'requires Linux x86-64 and Clang')"
    ],
}


def rust_declarations(text):
    for attrs, name in re.findall(r"(?m)^\s*((?:#\[[^]]*\]\s*)+)fn (\w+)\(", text):
        if re.search(r"#\[\s*test\s*\]", attrs):
            yield name, "ignored" if re.search(r"#\[\s*ignore\b", attrs) else "required"


def check_declarations(root, paths, frozen):
    expected = Counter((path, name, kind) for group in (frozen, ADDITIONAL_CHECKS)
                       for path, cases in group.items() if path.endswith(".rs") for name, kind in cases.items())
    actual = Counter()
    for path in paths:
        if path == "build.rs" or path.startswith(("src/", "tests/")) and path.endswith(".rs"):
            for name, kind in rust_declarations((root / path).read_text()):
                actual[path, name, kind] += 1
    if expected != actual:
        raise ValueError(f"changed Rust checks: missing {expected - actual}, extra {actual - expected}")

    path = "scripts/test_self_host.py"
    prior = []
    additions = {}
    for cls in ast.parse((root / path).read_text()).body:
        if not isinstance(cls, ast.ClassDef):
            continue
        for method in cls.body:
            if not isinstance(method, ast.FunctionDef) or not method.name.startswith("test_"):
                continue
            name = method.name
            decorators = [ast.unparse(d) for d in method.decorator_list]
            if cls.name != "SelfHost" or name not in ADDITIONAL_CHECKS[path]:
                prior.append((cls.name, name, decorators))
                continue
            kind = ADDITIONAL_CHECKS[path][name]
            if name in additions or decorators != CHECK_DECORATORS[kind]:
                raise ValueError(f"duplicate or reclassified check: {path}:{name}")
            additions[name] = kind
    if additions != ADDITIONAL_CHECKS[path]:
        raise ValueError(f"changed additional checks in {path}: {additions}")
    if digest(sorted(prior)) != "f00500c896165f56045ba2b9895a0856b04d6ca11d0dcb5cbe1b0c9449678c6c":
        raise ValueError(f"changed pre-merge test declarations in {path}")


def checks(root):
    result = {}
    for block in (root / "scripts/retirement-checks.txt").read_text().strip().split("\n\n"):
        path, *cases = block.splitlines()
        text = (root / path).read_text()
        if path.endswith(".rs"):
            found = {("ignored " if kind == "ignored" else "") + name for name, kind in rust_declarations(text)}
        else:
            found = {node.name for node in ast.walk(ast.parse(text)) if isinstance(node, ast.FunctionDef)}
        missing = set(cases) - found
        if missing:
            raise ValueError(f"missing checks in {path}: {sorted(missing)}")
        result[path] = {case.removeprefix("ignored "): "ignored" if case.startswith("ignored ") else "required"
                        for case in cases}
    return result


def digest(value):
    return hashlib.sha256(json.dumps(value, sort_keys=True).encode()).hexdigest()


def review(root, compiler, change):
    kind = change["kind"]
    if kind not in ("correctness", "compatibility"):
        if compiler == "rust":
            raise ValueError("Rust permits only correctness and compatibility maintenance")
        if kind != "feature" or DEPENDENCIES.get(change.get("tool"), {}).get("status") != "open":
            raise ValueError("a feature must identify an existing Rust tool")
    if not change["need"].strip():
        raise ValueError("document the migration need or maintenance reason")
    path, _, name = change["test"].partition(":")
    if re.fullmatch(r"scripts/test_\w+\.py", path) and name.startswith("test_"):
        for cls in ast.parse((root / path).read_text()).body:
            if isinstance(cls, ast.ClassDef):
                for method in cls.body:
                    if isinstance(method, ast.FunctionDef) and method.name == name and any(
                            isinstance(node, ast.Call) and isinstance(node.func, ast.Attribute)
                            and node.func.attr.startswith("assert") for node in ast.walk(method)):
                        return
    raise ValueError(f"missing independent test: {change['test']}")


ORIGINAL = {
    "rust": "76f23562b5ecc269c84851cd18ea385fe2e2c8a545cfcb7e7cc819b8e8c42065",
    "bootstrap": "28cb40e0d83ee81bb0152aa2d489e2dd8f2af9a1978af8ce9730436f8efbd009",
}

FREEZE = {
    "revision": "697981857a3675f7e191db706c247b02b1979aa5",
    "feature": "Pure functions with bodies derived from exact postconditions",
    "status": "unresolved",
    "sources": {
        "rust": {
            "before": "76f23562b5ecc269c84851cd18ea385fe2e2c8a545cfcb7e7cc819b8e8c42065",
            "after": "0a1d4e719e902ded612070f8bd7e09421cd341e22cb96ed7050c70f506eea0a0",
        },
        "bootstrap": {
            "before": "dc894e72efed7b8f67ecfce89abc86d04f8d0f308fe257d40ce9d90bd9810529",
            "after": "1c26b7cb522f3bd45b5da94932339f6cbed1f7613ce8732398d63d004f648792",
        },
    },
}


def reviewed_endpoint(root, compiler, previous, records):
    for change in records:
        review(root, compiler, change)
        if change["before"] != previous:
            raise ValueError(f"incomplete {compiler} change history")
        previous = change["after"]
    return previous


def changes(root, paths):
    history = json.loads((root / "scripts/retirement-changes.json").read_text())
    prior = {"rust": [], "bootstrap": history["bootstrap"][:17]}
    if history.keys() != prior.keys() or digest(prior) != "047363904c6801c9372d6ec5b5ca3c6f3bcf5bd284a44801c2bbeb72a8609cb6":
        raise ValueError("changed review history before the unresolved freeze")
    sources = {"rust": {}, "bootstrap": {}}
    for path in sorted(paths):
        if path.startswith("src/") and path.endswith(".rs") or path == "build.rs":
            compiler = "rust"
        elif path.startswith("bootstrap/") and path.endswith((".gilt", ".in", ".h", ".c")):
            compiler = "bootstrap"
        else:
            continue
        sources[compiler][path] = hashlib.sha256((root / path).read_bytes()).hexdigest()
    for compiler, files in sources.items():
        current = digest(files)
        previous = reviewed_endpoint(root, compiler, ORIGINAL[compiler], prior[compiler])
        transition = FREEZE["sources"][compiler]
        if transition["before"] != previous:
            raise ValueError(f"incomplete {compiler} history before the unresolved freeze")
        later = history[compiler][len(prior[compiler]):]
        previous = reviewed_endpoint(root, compiler, transition["after"], later)
        if current != previous:
            raise ValueError(f"unreviewed {compiler} change: before {previous}, after {current}")
    return history


PINS = {
    "commands": "2f3bbe28eab3dfe7a80989f5e3f25cf91d1bec34641890b79ad33bba6d43bd1e",
    "dependencies": "a5d1a4840bac0863798951efdfc5c4523c22dadad5b775f527f5c81f26213483",
    "checks": "c5f94ed9c1be7e74e17ddc906662283ebcb1ba11bd874785cb7f3c2e1e75a7ee",
    "crates": "f9604ef7646d16d8298b8eba64cdad1fa5ba145a4c0f47c103a42fda45305ae9",
}


def inventory(root=ROOT):
    for row in DEPENDENCIES.values():
        for path in row["files"]:
            if not (root / path).is_file() or not (root / path).stat().st_size:
                raise ValueError(f"missing check: {path}")
    paths = subprocess.check_output(["git", "ls-files", "-z", "--cached", "--others", "--exclude-standard"],
                                    cwd=root).decode().split("\0")
    report = dict(baseline=BASELINE, commands=commands(), dependencies=deepcopy(DEPENDENCIES), checks=checks(root),
                  paths=classify(root, paths), crates=crates(root), changes=changes(root, paths),
                  freeze=deepcopy(FREEZE), additional_checks=deepcopy(ADDITIONAL_CHECKS))
    for group, expected in PINS.items():
        if digest(report[group]) != expected:
            raise ValueError(f"changed retirement {group} against {BASELINE}")
    check_declarations(root, paths, report["checks"])
    return report


def validate(report):
    expected = inventory()
    if report.keys() != expected.keys():
        raise ValueError("invalid inventory fields")
    for key in expected:
        if report[key] != expected[key]:
            raise ValueError(f"changed retirement {key}")


EDITOR_ONLY = {
    "integer_alias_hover_survives_a_formatting_error_in_another_declaration",
    "navigation_keeps_original_ranges_after_an_incomplete_declaration",
    "recovered_hover_distinguishes_a_function_and_its_parameter",
    "recovery_resumes_only_after_renaming_a_legacy_document",
}


def rust_results(log):
    target = None
    results = set()
    for line in log.splitlines():
        if line.lstrip().startswith("Running "):
            header = re.fullmatch(r"\s*Running (?:unittests )?(\S+\.rs) \(.+\)", line)
            target = header[1] if header else None
        elif line.startswith("test result:"):
            target = None
        elif target and (case := re.fullmatch(r"test ([\w:]+) \.\.\. ok", line)):
            results.add((target, case[1]))
    return results


def qualify(report, default, recovery, navigation):
    validate(report)
    runs = {"default": rust_results(default), "recovery": rust_results(recovery),
            "editor": rust_results(navigation)}
    missing = []
    counts = {"required": 0, "ignored": 0}
    for path, cases in report["additional_checks"].items():
        if path.endswith(".rs"):
            for name, kind in cases.items():
                if (path, name) not in runs["default"]:
                    missing.append(f"default {kind} {path}:{name}")
    for path, cases in report["checks"].items():
        if not path.endswith(".rs"):
            continue
        root, *modules = Path(path).with_suffix("").parts
        if root == "src":
            target = "src/main.rs" if modules[0] in ("build", "wasm") else "src/lib.rs"
        else:
            target = f"tests/{modules.pop(0)}.rs"
        for name, kind in cases.items():
            profiles = ["default"]
            if path == "src/lsp/recovery.rs":
                profiles = ["recovery"]
            elif target == "tests/navigation.rs":
                profiles = ["editor"] if name in EDITOR_ONLY else ["default", "editor"]
            for profile in profiles:
                if (target, "::".join([*modules, name])) not in runs[profile]:
                    missing.append(f"{profile} {kind} {path}:{name}")
            counts[kind] += 1
    if missing:
        raise ValueError("missing successful Rust tests:\n" + "\n".join(missing))
    return counts


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--qualify", nargs=3, type=Path, metavar=("DEFAULT", "RECOVERY", "NAVIGATION"))
    args = parser.parse_args()
    try:
        report = inventory()
        if args.qualify:
            report = qualify(report, *(path.read_text() for path in args.qualify))
        print(json.dumps(report, indent=2, sort_keys=True))
    except (ValueError, KeyError, OSError, subprocess.CalledProcessError) as error:
        sys.exit(f"retirement inventory: {error}")
