import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile

from compare_installed import CHECKS, TARGETS as PINNED_TARGETS, observe
from installed_gates import INTEGER_REPLAY
from installed_workflows import BUILD_USAGE, unsupported


TARGETS = (*PINNED_TARGETS, "native sharedlib llvm")
INSTALLED = {"native exe c", "native exe direct", "native object direct", "native staticlib direct",
             "macos-arm64 exe direct", "macos-x86_64 exe direct", "macos-arm64 sharedlib llvm",
             "web module javascript", "wasm module c", "native sharedlib direct",
             "native exe llvm", "native sharedlib llvm", "native sharedlib c",
             "linux-arm64 exe direct", "linux-arm64 object direct", "linux-arm64 sharedlib direct",
             "windows-x86_64 exe direct", "windows-arm64 exe direct", "windows-x86_64 sharedlib llvm"}
LINKED_CLIENTS = {"native sharedlib llvm", "native object direct", "native staticlib direct",
                  "native sharedlib direct"}
UNSUPPORTED = {"native module", "web exe", "wasm exe"}
EXES = ("native exe c", "linux-arm64 exe direct", "macos-arm64 exe direct",
        "macos-x86_64 exe direct", "windows-x86_64 exe direct", "windows-arm64 exe direct")
MODULES = ("web module javascript", "wasm module wasm")
ALL = {
    "all": EXES + MODULES,
    "all --emit exe": EXES,
    "all --emit module": MODULES,
    "all --emit object": ("native object direct", "linux-arm64 object direct"),
    "all --emit sharedlib": ("native sharedlib direct", "linux-arm64 sharedlib direct",
                             "macos-arm64 sharedlib llvm", "windows-x86_64 sharedlib llvm"),
    "all --emit staticlib": ("native staticlib direct",),
}
INSTALLED_ALL = {
    "all": ("native exe c", "web module javascript", "wasm module c"),
    "all --emit exe": ("native exe c",),
    "all --emit module": ("web module javascript", "wasm module c"),
    "all --emit object": ("native object direct",),
    "all --emit sharedlib": ("native sharedlib direct",),
    "all --emit staticlib": ("native staticlib direct",),
}
RUNTIME_ABI = {
    "web module javascript": ("gilt-js-v2", "program.mjs"),
    "wasm module wasm": ("gilt-wasm-v1", "program.wasm"),
    "native sharedlib c": ("x86_64-linux-sysv-gilt-v2", "libprogram.so"),
}
ABI = {
    "native exe direct": ("x86_64-linux", "program"),
    "native object direct": ("x86_64-linux-sysv-gilt-v1", "program.o"),
    "native staticlib direct": ("x86_64-linux-sysv-gilt-v1", "libprogram.a"),
    "native sharedlib direct": ("x86_64-linux-sysv-gilt-v1", "libprogram.so"),
    "native sharedlib llvm": ("x86_64-linux-sysv-gilt-v1", "libprogram.so"),
    "native sharedlib c": ("x86_64-linux-sysv-gilt-c-v1", "libprogram.so"),
    "linux-arm64 exe direct": ("aarch64-linux", "program"),
    "linux-arm64 object direct": ("aarch64-linux-aapcs64-gilt-v1", "program.o"),
    "linux-arm64 sharedlib direct": ("aarch64-linux-aapcs64-gilt-v1", "libprogram.so"),
    "macos-arm64 exe direct": ("aarch64-apple-darwin", "program"),
    "macos-x86_64 exe direct": ("x86_64-apple-darwin", "program"),
    "windows-x86_64 exe direct": ("x86_64-windows", "program.exe"),
    "windows-arm64 exe direct": ("aarch64-windows", "program.exe"),
    "windows-x86_64 sharedlib llvm": ("x86_64-windows-gilt-v1", "program.dll"),
    "macos-arm64 sharedlib llvm": ("aarch64-apple-darwin-gilt-v1", "libprogram.dylib"),
    "web module javascript": ("es-module", "program.mjs"),
    "wasm module wasm": ("wasm", "program.wasm"),
    "wasm module c": ("gilt-wasm-v1", "program.wasm"),
}


def advertised(compiler, listing):
    expected = INSTALLED | UNSUPPORTED
    if compiler == "production":
        expected = set(TARGETS) - ALL.keys()
        expected |= {route.split()[0] + " module" for route in expected if " exe " in route}
        expected |= UNSUPPORTED
    routes = {}
    for line in listing.splitlines():
        if not line or line.startswith(("verification ", "build missing ", "JSON baseline ")):
            continue
        if line == "translation validation native exe direct linux-x86-64-u8-v1":
            continue
        route, *details = re.split(r" (available|missing|unsupported)\b", line)
        if route in routes or (not details and route != "linux-x86_64 alias native"):
            raise ValueError(f"invalid target listing: {line}")
        routes[route] = "missing" if "missing" in details else details[0] if details else "available"
    if routes.keys() != expected:
        raise ValueError(f"target matrix changed: {sorted(routes.keys() ^ expected)}")
    for route, status in routes.items():
        if (status == "unsupported") != (len(route.split()) == 2):
            raise ValueError(f"support changed: {route}")
    return routes


def requires_validation(compiler, route, runtime, scalar):
    return (compiler == "production" and route == "native exe direct"
            and not runtime and scalar == "u8")


def artifact_identity(compiler, route, runtime, combined):
    target, _, backend = route.split()
    if route in ("native exe c", "native exe llvm"):
        cc = os.environ.get("CC", "gcc") if compiler == "installed" else "gcc"
        tool = "clang" if backend == "llvm" else cc
        flags = ["--target=x86_64-linux-gnu"] if compiler == "installed" and backend == "llvm" else []
        abi = subprocess.check_output([tool, *flags, "-dumpmachine"], text=True).strip()
        path = "program"
    elif compiler == "installed" and target == "web":
        abi, path = RUNTIME_ABI[route]
    elif runtime and route in RUNTIME_ABI:
        abi, path = RUNTIME_ABI[route]
    else:
        abi, path = ABI[route]
    if combined and target not in ("native", "web", "wasm"):
        path = f"{target}/{path}"
    return dict(target=target, backend=backend, abi=abi, path=path)


def evidence(compiler, route, report, runtime=False, combined=False, scalar="u8", identity=None):
    expected = (identity or artifact_identity(compiler, route, runtime, combined)).copy()
    path = expected.pop("path")
    proof = (report["source_proof"] or {}).get("status", "not-run")
    validate = requires_validation(compiler, route, runtime, scalar)
    if proof != ("not-run" if runtime else "passed") or report["executables_validated"] is not validate:
        raise ValueError("unexpected source proof or validation")
    expected.update(execution="not-run", translation_validation="not-run")
    if validate:
        expected.update(translation_validation="passed", inputs_checked=256)
    if not runtime:
        if report["certificate_replay"] != "not-run":
            raise ValueError("unexpected certificate_replay")
        expected["certificate_replay"] = "not-run"
    paths = [item["path"] for item in report["artifacts"]]
    if route in LINKED_CLIENTS or route == "linux-arm64 object direct" or " sharedlib " in route:
        required = [path, str(Path(path).with_name("program.h"))]
        if route == "windows-x86_64 sharedlib llvm":
            required.append(str(Path(path).with_name("program.lib")))
        if sorted(paths) != sorted(required):
            raise ValueError(f"expected {required}, got {paths}")
    if path not in paths:
        raise ValueError(f"missing {path}")
    for item in report["artifacts"]:
        for field, value in expected.items():
            if (field == "abi" and compiler == "installed" and not runtime
                    and route == "native exe c" and field not in item):
                continue
            if item[field] != value:
                raise ValueError(f"{field}: expected {value}, got {item[field]}")
    return {"source_proof": proof, "path": path, "certificate_replay": "not-run", **expected}


IDENTITY = "fn identity(x: u8) -> u8 ensures result == x; { x }\n"
TAGGED_IDENTITY = """fn identity(x: Option<u8>) -> Option<u8>
ensures match x {
    None => match result { None => true, Some(v) => false },
    Some(n) => match result { None => false, Some(v) => n == v }
}; { x }
"""
RUNTIME_IDENTITY = "fn identity(x: u8) -> u8 { x }\n"


def case(compiler, command, scalar, expected, **fields):
    return dict(compiler=compiler, command=command, dialect="pure", type=scalar,
                expected=expected, target=None, abi=None, source_proof="not-run",
                execution="not-run", certificate_replay="not-run",
                translation_validation="not-run", matches=False) | fields


def run(work, *argv, data="", **env):
    return subprocess.run(argv, cwd=work, input=data, capture_output=True, text=True,
                          timeout=60, env=dict(os.environ, HOME=str(work), TMPDIR=str(work), **env))


def type_rejection(compiler, status, scalar, error):
    expression = "result == x"
    start = IDENTITY.replace("u8", scalar).index(expression)
    if scalar != "string" or (error["start"], error["end"]) != (start, start + len(expression)):
        return False
    if compiler == "production":
        return (status == 1 and error.get("code") == "unsupported"
                and error["message"] == "symbolic verification supports string lengths and bounds, "
                "but not string content comparisons")
    return (status == 2 and error.get("code") == "unsupported-proof"
            and error.get("message") == "unsupported string content reasoning; use string lengths or bounds"
            and error.get("expression") == expression)


def source_cases(compiler, tool):
    for command, expected in CHECKS.items():
        result = observe(tool, command, *expected)
        outcome = "type-checked" if "--edition" in command else "counterexample"
        yield case(compiler, command, "u8", outcome, **result)
    identities = ("bool", "u8", "u64", "u16", "u32", "i8", "i16", "i32", "i64", "f32", "f64")
    proofs = [(scalar, "identity") for scalar in identities]
    proofs.extend([("string", "length"), ("string", "content")])
    for scalar, operation in proofs:
        supported = operation != "content"
        source = IDENTITY.replace("u8", scalar)
        if operation == "length":
            source = source.replace("result == x", "result.scalar_count == x.scalar_count")
        if scalar in ("f32", "f64"):
            operation = "threshold"
            fixture = "threshold.gilt" if scalar == "f32" else "threshold64.gilt"
            source = (Path(__file__).resolve().parents[1] / "tests/fixtures" / fixture).read_text()
        with tempfile.TemporaryDirectory() as work:
            Path(work, "probe.gilt").write_text(source)
            result = run(work, tool, "prove", "probe.gilt", "--json")
            row = case(compiler, "prove probe.gilt --json", scalar,
                       "proved" if supported else "unsupported", exit=result.returncode,
                       stdout=result.stdout, stderr=result.stderr, operation=operation)
            report = json.loads(result.stdout)
            if supported:
                row["matches"] = result.returncode == 0 and report["status"] == "passed"
                row["source_proof"] = report["status"]
            else:
                status = "failed" if compiler == "production" else "invalid"
                diagnostics = report.get("diagnostics")
                row["matches"] = (report["status"] == status and bool(diagnostics)
                                  and (compiler == "production" or (len(diagnostics) == 1 and not result.stderr))
                                  and type_rejection(compiler, result.returncode, scalar, diagnostics[0]))
            yield row
    if compiler == "production":
        with tempfile.TemporaryDirectory() as work:
            root = Path(work)
            for scalar, action, replay in (("bool", "--generate", "not_run"),
                                           ("bool", "--replay", "passed"),
                                           ("u16", "--replay", "failed")):
                inputs(root, scalar)
                command = ("obligation probe.gilt --function identity --baseline base.json "
                           f"{action} certificate --json")
                result = run(root, tool, *command.split())
                report = json.loads(result.stdout)
                matches = (report["certificate_replay"] == replay and report["proof"] == "not_run"
                           and report["execution"] == report["translation_validation"] == "not_run")
                if scalar == "u16":
                    error = report["diagnostic"]
                    matches &= (result.returncode == 1 and error["code"] == "unsupported"
                                and (error["start"], error["end"]) == (15, 18))
                else:
                    matches &= result.returncode == 0
                yield case(compiler, command, scalar, "unsupported" if scalar == "u16" else "accepted",
                           certificate_replay=report["certificate_replay"].replace("_", "-"),
                           matches=matches, exit=result.returncode, stdout=result.stdout,
                           stderr=result.stderr)


def snapshot(root):
    return {path.relative_to(root): (path.lstat().st_mode,
            path.readlink() if path.is_symlink() else path.read_bytes() if path.is_file() else None)
            for path in root.rglob("*")}


def inputs(root, scalar="u8", guarded=False):
    source = IDENTITY.replace("u8", scalar)
    ensures = "(result == x)"
    if scalar == "Option<u8>":
        ensures = ("match x { None => match result { None => true, Some(v) => false }, "
                   "Some(n) => match result { None => false, Some(v) => (n == v) } }")
        source = TAGGED_IDENTITY
    if guarded:
        source = source.replace("ensures", "requires x < 10; ensures")
    (root / "probe.gilt").write_text(source)
    contract = {"parameters": [["x", scalar]], "returns": scalar,
                "requires": ["(x < 10)"] if guarded else [], "ensures": [ensures]}
    (root / "base.json").write_text(json.dumps({
        "schema_version": 1, "semantics": "proof-pure-unsigned-v2",
        "functions": {"identity": contract}}))


BUILD = "build probe.gilt --baseline base.json"
MODULE_ERROR = "use --target web or --target wasm with --emit module and no native backend"


def driver_replay(tool, producer):
    with tempfile.TemporaryDirectory() as work:
        root = Path(work)
        inputs(root, "bool")
        with open(producer, "rb") as binary:
            digest = hashlib.file_digest(binary, "sha256").hexdigest()
        run(root, producer, "obligation", "probe.gilt", "--function", "identity",
            "--baseline", "base.json", "--generate", "certificate", "--json").check_returncode()
        for scalar, out in (("bool", "release"), ("u8", "refused")):
            inputs(root, scalar)
            before = snapshot(root)
            command = f"{BUILD} --target native --require-replay certificate --out {out}"
            result = run(root, tool, *command.split(), GILT_REPLAY_PRODUCER_SHA256=digest)
            row = case("installed", command, scalar, "published" if scalar == "bool" else "rejected",
                       target="native", exit=result.returncode, stdout=result.stdout, stderr=result.stderr)
            if scalar == "u8":
                reason = "gilt obligation: " + INTEGER_REPLAY
                unchanged = before == snapshot(root)
                row.update(unchanged=unchanged, reason=reason,
                           matches=unchanged and result.returncode == 1 and not result.stdout
                           and result.stderr == reason + "\n")
                if row["matches"]:
                    row["certificate_replay"] = "failed"
            elif result.returncode == 0:
                report = json.loads((root / out / "build.json").read_text())
                artifact, = report["artifacts"]
                replay = report["replay"]
                row.update(source_proof=report["source_proof"]["status"],
                           certificate_replay=report["certificate_replay"], path=artifact["path"],
                           execution=artifact["execution"], translation_validation=artifact["translation_validation"])
                row["matches"] = (row["source_proof"] == row["certificate_replay"] == "passed"
                                  and replay["compiler_sha256"] == digest and replay["status"] == "replayed"
                                  and replay["certificate_replay"] == artifact["certificate_replay"] == "passed"
                                  and artifact["target"] == "native" and artifact["backend"] == "c"
                                  and row["execution"] == row["translation_validation"] == "not-run"
                                  and row["path"] == "program" and (root / out / "program").stat().st_size > 0)
            yield row


def rejected(compiler, tool, flags, reason, scalar="u8", guarded=False, out="candidate",
             runtime=False, capability=None):
    with tempfile.TemporaryDirectory() as work:
        root = Path(work)
        if runtime:
            (root / "probe.gilt").write_text(RUNTIME_IDENTITY)
        else:
            inputs(root, scalar, guarded)
        prior = root / "release"
        prior.mkdir()
        for name in ("program", "program.mjs", "program.wasm", "build.json"):
            (prior / name).write_bytes(b"previous " + name.encode())
        before = snapshot(root)
        command = f"{'runtime probe.gilt' if runtime else BUILD} {flags} --out {out}"
        result = run(root, tool, *command.split())
        unchanged = before == snapshot(root)
        matches = scalar != "u16" and result.returncode == 2 and reason in result.stderr
        if capability:
            matches &= result.stdout == "" and result.stderr == unsupported(capability, reason + "\n")
        if guarded:
            matches &= "targets: web,wasm" in result.stderr
        proof = "unreported" if guarded else "not-run"
        validation = "not-run"
        if result.returncode == 1 and "--require-translation-validation" in flags and scalar == "u16":
            report = json.loads(result.stdout)
            artifact, = report["artifacts"]
            proof = report["source_proof"]["status"]
            validation = artifact["translation_validation"]
            matches = (proof == "passed" and validation == "unsupported"
                       and artifact["inputs_checked"] == 0 and artifact["reason"] == reason)
        elif scalar == "u16" and result.returncode == 1:
            errors = json.loads(result.stdout).get("diagnostics")
            error = errors[0] if errors else {}
            matches = (error.get("code") == "unsupported"
                       and reason in error["message"] and (error["start"], error["end"]) == (15, 18))
        return case(compiler, command, scalar, "rejected", exit=result.returncode,
                    dialect="runtime" if runtime else "pure",
                    source_proof=proof, translation_validation=validation,
                    target=re.findall(r"--target (\S+)", flags), reason=reason,
                    stdout=result.stdout, stderr=result.stderr, unchanged=unchanged,
                    matches=matches and unchanged)


def build_flags(route):
    target, emit, backend = route.split()
    if emit == "alias":
        return f"--target {target} --emit exe", "native exe c"
    flags = f"--target {target} --emit {emit}"
    if emit != "module":
        flags += f" --backend {backend}"
    return flags, route


def execute(out, route, runtime, scalar, compiler):
    bounds = {"u16": (0, 65535), "u32": (0, 4294967295), "u64": (0, 18446744073709551615),
              "i8": (-128, 127), "i16": (-32768, 32767),
              "i32": (-2147483648, 2147483647), "i64": (-9223372036854775808, 9223372036854775807)}
    minimum, maximum = bounds.get(scalar, (0, 255))
    if route.startswith("native exe"):
        if compiler == "installed" and route == "native exe c" and not runtime:
            with (out / "program").open("rb") as binary:
                header = binary.read(20)
            if header[:6] != b"\x7fELF\x02\x01" or header[18:] != b"\x3e\x00":
                raise ValueError("expected an x86-64 ELF executable")
        result = run(out, "./program", data="" if runtime else f"0 {minimum}\n0 {maximum}\n")
        expected = "73\n" if runtime else f"{minimum}\n{maximum}\n"
    elif route in LINKED_CLIENTS:
        if route == "native sharedlib llvm":
            body = """
    if (gilt_abi_version() != 1) return 1;
    for (int i = -1; i < 256; ++i) {
        gilt_tagged_v1 input = {i >= 0, {0}, i < 0 ? 0 : i};
        gilt_tagged_v1 output = {2, {0}, 256};
        if (gilt_v1_identity(input, &output) || memcmp(&input, &output, sizeof input)) {
            fprintf(stderr, "optional byte identity failed at %d (-1 means None)\\n", i);
            return 2;
        }
    }
"""
        else:
            body = """
    for (int i = 0; i < 256; ++i) {
        uint8_t output = 255 - i;
        if (gilt_v1_identity(i, &output) || output != i) {
            fprintf(stderr, "identity(%d): expected %d, got %d\\n", i, i, output);
            return 1;
        }
    }
"""
        if route == "native sharedlib direct":
            body = "    if (gilt_abi_version() != 1) return 2;\n" + body
        client = '#include "program.h"\n#include <stdio.h>\n#include <string.h>\nint main(void) {\n' + body + "}\n"
        result = run(out, "gcc", "-std=c11", "-Werror", "-x", "c", "-", "-x", "none",
                     "./" + ABI[route][1], "-o", "client", data=client)
        if result.returncode:
            raise ValueError(result.stderr)
        result = run(out, "./client")
        expected = ""
    elif route == "native sharedlib c" and not runtime:
        result = run(out, sys.executable, "-c", f"""
import ctypes as c
identity = c.CDLL("./libprogram.so").gilt_c_v1_identity
word = c.c_int64 if {minimum} < 0 else c.c_uint64
identity.argtypes = [word, c.POINTER(word)]
for value in ({minimum}, {maximum}):
    output = word(1)
    status = identity(value, c.byref(output))
    if status or output.value != value:
        raise SystemExit(f"identity({{value}}): status {{status}}, expected {{value}}, got {{output.value}}")
""")
        expected = ""
    elif route == "native sharedlib c":
        result = run(out, sys.executable, "-c", """
import ctypes as c
lib = c.CDLL("./libprogram.so")
if lib.gilt_abi_version() != 2:
    raise SystemExit(1)
for value in (0, 255):
    output = c.c_uint64(1)
    status = lib.gilt_v2_identity(c.byref(c.c_uint64(value)), c.c_size_t(1),
                                  c.byref(output), c.c_size_t(1))
    if status or output.value != value:
        raise SystemExit(f"identity({value}): status {status}, expected {value}, got {output.value}")
""")
        expected = ""
    elif route.startswith("web "):
        suffix = "n" if scalar in ("i64", "u64") else ""
        result = run(out, "node", "--input-type=module", "-e",
                     "import assert from 'node:assert/strict';"
                     "import {identity} from './program.mjs';"
                     f"for(const x of [{minimum}{suffix},{maximum}{suffix}]) "
                     "assert.equal(identity(x),x);"
                     f"assert.throws(()=>identity({'0' if suffix else '0n'}))")
        expected = ""
    elif route.startswith("wasm "):
        result = run(out, "node", "-e",
                     "const assert=require('node:assert/strict');"
                     "const bytes=require('fs').readFileSync('program.wasm');"
                     "const {identity}=new WebAssembly.Instance(new WebAssembly.Module(bytes)).exports;"
                     f"for(const x of [0,{maximum}]) assert.equal(identity(x),x);"
                     "assert.throws(()=>identity(0n),TypeError);"
                     f"assert.throws(()=>identity({maximum+1}),WebAssembly.RuntimeError)")
        expected = ""
    else:
        return "not-run"
    if result.returncode or result.stdout != expected:
        raise ValueError(f"execution exit {result.returncode}: expected {expected!r}, "
                         f"got {result.stdout!r}; {result.stderr}")
    return "passed"


def publish(compiler, tool, route, runtime=False, scalar="u8"):
    if route == "native sharedlib llvm":
        scalar = "Option<u8>"
    if route in ALL:
        command = f"{BUILD} --target {route} --out release"
        outputs = INSTALLED_ALL[route] if compiler == "installed" else ALL[route]
    elif runtime and route in ("module", "sharedlib"):
        command = f"runtime probe.gilt --emit {route} --out release"
        modules = INSTALLED_ALL["all --emit module"] if compiler == "installed" else MODULES
        outputs = modules if route == "module" else ("native sharedlib c",)
    elif runtime:
        scalar = "u64"
        outputs = (route,)
        command = f"runtime probe.gilt --backend {route.split()[-1]} --out release"
    else:
        flags, resolved = build_flags(route)
        outputs = (resolved,)
        if requires_validation(compiler, resolved, runtime, scalar):
            flags += " --require-translation-validation"
        command = f"{BUILD} {flags} --out release"
    row = case(compiler, command, scalar, "published",
               dialect="runtime" if runtime else "pure", route=route, target=route.split()[0])
    if compiler == "installed" and route in ALL:
        selected = {item.split()[0] for item in outputs}
        row["missing_production_targets"] = sorted({item.split()[0] for item in ALL[route]} - selected)
    with tempfile.TemporaryDirectory() as work:
        root = Path(work)
        if runtime:
            source = "program { print(73); }\n" if scalar == "u64" else RUNTIME_IDENTITY
            (root / "probe.gilt").write_text(source)
        else:
            inputs(root, scalar)
        result = run(root, tool, *command.split())
        row.update(exit=result.returncode, stderr=result.stderr)
        if result.returncode:
            yield row | {"stdout": result.stdout}
            return
        out = root / "release"
        try:
            report = json.loads((out / "build.json").read_text())
            artifacts = report["artifacts"]
            if {a["target"] for a in artifacts} - {r.split()[0] for r in outputs}:
                raise ValueError("unexpected published targets")
        except (ValueError, KeyError, OSError) as error:
            yield row | {"error": str(error)}
            return
        for resolved in outputs:
            target = resolved.split()[0]
            output = row | {"target": target}
            try:
                identity = artifact_identity(compiler, resolved, runtime, route in ALL)
                output.update(identity)
                group = [a for a in artifacts if a["target"] == target]
                checked = evidence(compiler, resolved, dict(report, artifacts=group),
                                   runtime, route in ALL, scalar, identity)
                output.update(checked)
                if compiler == "installed" and " sharedlib " in resolved and target != "native":
                    for artifact in group:
                        data = (out / artifact["path"]).read_bytes()
                        if not data or hashlib.sha256(data).hexdigest() != artifact["sha256"]:
                            raise ValueError(f"invalid artifact: {artifact['path']}")
                elif not (out / checked["path"]).stat().st_size:
                    raise ValueError(f"empty artifact: {checked['path']}")
                output["execution"] = "failed"
                output["execution"] = execute(out, resolved, runtime, scalar, compiler)
                output["matches"] = output["execution"] != "failed"
            except (ValueError, KeyError, OSError, subprocess.SubprocessError) as error:
                output["error"] = str(error)
            yield output


def matrix(compiler, tool, producer=None):
    with tempfile.TemporaryDirectory() as work:
        listing = run(work, tool, "build", "--list-targets")
    listing.check_returncode()
    routes = advertised(compiler, listing.stdout)
    yield from source_cases(compiler, tool)
    for route, status in routes.items():
        if status == "unsupported":
            target, emit = route.split()
            reason = MODULE_ERROR if compiler == "installed" else f"unsupported target {target} with --emit {emit}"
            yield rejected(compiler, tool, f"--target {target} --emit {emit}", reason,
                           capability="emit" if compiler == "installed" else None)
        elif status == "missing":
            yield case(compiler, "build --list-targets", "u8", "published",
                       route=route, target=route.split()[0], error="missing tools",
                       listing=listing.stdout)
        else:
            yield from publish(compiler, tool, route)
    for route in ALL:
        if compiler == "installed" and route not in INSTALLED_ALL:
            yield rejected(compiler, tool, f"--target {route}",
                           BUILD_USAGE.removeprefix("gilt: ").rstrip(), capability="emit")
        else:
            yield from publish(compiler, tool, route)
    for backend in ("c", "direct"):
        yield from publish(compiler, tool, f"native exe {backend}", runtime=True)
    for emit in ("module", "sharedlib"):
        yield from publish(compiler, tool, emit, runtime=True)
    mixed = "--target web --target wasm"
    if compiler == "production":
        for scalar in ("u16", "u32", "u64", "i8", "i16", "i32", "i64"):
            for route in ("native exe c", "native sharedlib c"):
                yield from publish(compiler, tool, route, scalar=scalar)
        for scalar in ("u16", "u32", "u64", "i8", "i16", "i32", "i64"):
            yield from publish(compiler, tool, "web module javascript", scalar=scalar)
        for route in ("wasm module wasm", "native exe llvm", "native exe direct"):
            yield from publish(compiler, tool, route, scalar="u16")
        yield rejected(compiler, tool, "--target native --target web",
                       "code generation does not support `u16`", scalar="u16")
        yield rejected(compiler, tool, "--target native --backend direct --require-translation-validation",
                       "expected one function with one u8 or 1 to 16 u64 arguments "
                       "and a matching integer or bool result", scalar="u16")
        yield rejected(compiler, tool, mixed, "wasm requires total functions", guarded=True)
        conflict = "build output must be a new directory"
    else:
        yield rejected(compiler, tool, "--emit staticlib --backend llvm",
                       "--emit staticlib requires --backend direct", capability="backend")
        yield rejected(compiler, tool, mixed + " --backend c", MODULE_ERROR, capability="backend")
        yield rejected(compiler, tool, "--target native --require-translation-validation",
                       "translation validation requires one native direct executable", capability="proof")
        yield from driver_replay(tool, producer)
        conflict = "cannot publish build to a new directory"
    yield rejected(compiler, tool, mixed, conflict, out="release")


def main():
    parser = argparse.ArgumentParser(description="Check gilt support on Linux x86-64")
    parser.add_argument("production", type=Path)
    parser.add_argument("installed", type=Path)
    parser.add_argument("--out", type=Path, required=True)
    args = parser.parse_args()
    rows = []
    with args.out.open("x") as output:
        for compiler in ("production", "installed"):
            tool = getattr(args, compiler).resolve()
            try:
                rows.extend(matrix(compiler, tool, args.production.resolve()))
            except (ValueError, IndexError, KeyError, OSError, subprocess.SubprocessError) as error:
                rows.append(dict(compiler=compiler, matches=False, error=str(error)))
        json.dump(rows, output, indent=2)
        output.write("\n")
    return int(any(not row["matches"] for row in rows))


if __name__ == "__main__":
    raise SystemExit(main())
