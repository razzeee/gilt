from dataclasses import dataclass, field
import hashlib
from itertools import product
import json
import subprocess


IDENTITY = "fn identity(x: u8) -> u8\n    ensures (result == x);\n{\n    x\n}\n"
CONTRACT = {"schema_version": 1, "semantics": "proof-pure-unsigned-v2", "functions": {
    "identity": {"parameters": [["x", "u8"]], "returns": "u8", "requires": [], "ensures": ["(result == x)"]}}}
PROJECT = {
    "src/main.gilt": IDENTITY,
    "expected.gilt": "test typical { identity(7) == 7 }\n",
    "contracts.json": json.dumps({"src/main.gilt": CONTRACT}),
    "gilt.json": json.dumps({"edition": 1, "sources": ["src"], "verify": {
        "proof": "required", "contracts": "contracts.json", "examples": {"src/main.gilt": "expected.gilt"}}}),
}
PATHS = {"native": "program", "web": "program.mjs", "wasm": "program.wasm"}
OUTPUT = "".join(f"{i}\n" for i in range(256))
TREE = {"phase": "trusted-tree", "id": "380bd25280d50046d445727eaf05595f347306e6", "status": "selected"}
FILES = {"identity.gilt": IDENTITY, "trusted.gilt": IDENTITY}
SOURCE = "identity.gilt --baseline trusted.gilt"
SHARED = {"identity.gilt": IDENTITY, "trusted.json": json.dumps(CONTRACT)}
BUILD = "build identity.gilt --baseline trusted.json"
RUNTIME = "program { let x = arg(1); assert(x < 255); print(x+1); }\n"
INCREMENT = (("254", "255\n"), ("0", "1\n"), ("255", None))


@dataclass(frozen=True)
class Build:
    command: str
    files: dict
    targets: tuple
    backend: str
    env: dict = field(default_factory=dict, kw_only=True)
    pinned_web: bool = field(default=False, kw_only=True)
    runtime_outputs: tuple = field(default=INCREMENT, kw_only=True)


def native_cases():
    reviewed = """program {
    let x = arg(1);
    let y = 18446744073709551615;
    if x <= 18446744073709551614 { y = 1; }
    assert(y > 0);
    print(y);
}
"""
    source = reviewed.replace("{ y = 1; }", "{ y = x + 1; }")
    outputs = (("0", "1\n"), ("255", "256\n"), ("4294967295", "4294967296\n"),
               ("9223372036854775807", "9223372036854775808\n"),
               ("18446744073709551614", "18446744073709551615\n"),
               ("18446744073709551615", "18446744073709551615\n"),
               ("18446744073709551616", None), ("-1", None))
    for backend in ("c", "direct"):
        for mode in ("", " --verify --baseline reviewed.gilt"):
            files = {"successor.gilt": source}
            if mode:
                files["reviewed.gilt"] = reviewed
            command = f"runtime successor.gilt{mode} --backend {backend} --out app"
            yield command, [Build(command, files, ("native",), backend, runtime_outputs=outputs)]


def shared():
    for label, flags in (
        ("build FILE", ""), ("build FILE --baseline FILE", ""), ("build FILE --out DIR", ""),
        ("build FILE --backend BACKEND", " --backend direct"), ("build FILE --emit KIND", " --emit exe"),
        ("build FILE --target TARGET", " --target web"),
        ("build FILE --target TARGET ...", " --target native --target web"),
        ("native exe c", " --target native --emit exe --backend c"),
        ("native exe direct", " --target native --emit exe --backend direct"),
        ("web module javascript", " --target web --emit module"),
    ):
        targets = tuple(name for name in ("native", "web") if "--target "+name in flags) or ("native",)
        case = Build(BUILD+flags+" --out app", SHARED, targets, "direct" if "direct" in flags else "c",
                     pinned_web="web" in targets)
        yield label, case
    for flag in ("", " --backend c", " --backend direct", " --out DIR"):
        command = "runtime inc.gilt" + (flag if "backend" in flag else "") + " --out app"
        direct = "direct" in flag
        yield "runtime FILE"+flag, Build(command, {"inc.gilt": RUNTIME}, ("native",), "direct" if direct else "c",
                                         env={"CC": "./missing-cc", "PATH": "/missing"} if direct else {})


def cases():
    sources = (
        ("SOURCE", SOURCE, FILES),
        ("SOURCE --baseline SOURCE", SOURCE, FILES),
        ("SOURCE --baseline JSON", "identity.gilt --baseline trusted.json",
         {"identity.gilt": IDENTITY, "trusted.json": json.dumps(CONTRACT)}),
        ("--source FILE", "--source src/main.gilt", PROJECT),
        ("--source FILE --trusted-ref REF", "--source src/main.gilt --trusted-ref HEAD^", PROJECT),
    )
    for selected in product((False, True), repeat=4):
        names = [name for name, take in zip((*PATHS, "all"), selected) if take]
        flags = "".join(f" --target {name}" for name in names)
        for emit in ("", "exe", "module"):
            allowed = {"": tuple(PATHS), "exe": ("native",), "module": ("web", "wasm")}[emit]
            targets = tuple(name for name in PATHS if name in (names or ["native"])
                            or ("all" in names and name in allowed))
            if not set(targets) <= set(allowed):
                continue
            backends = ("", "c", "direct") if targets == ("native",) else ("",)
            for (pattern, source, files), backend, stream in product(sources, backends, ("", " --json")):
                options = flags + (f" --emit {emit}" if emit else "") + (f" --backend {backend}" if backend else "")
                command = f"build {source}{options} --out app{stream}"
                yield f"build {pattern}{options}{stream}", Build(command, files, targets, backend or "c")
    for label, flags, targets in (
        ("--target TARGET", "--target web", ("web",)),
        ("--target TARGET ...", "--target native --target wasm", ("native", "wasm")),
        ("--emit KIND", "--emit exe", ("native",)),
        ("--backend BACKEND", "--backend direct", ("native",)),
        ("--out DIR", "", ("native",)),
    ):
        command = f"build --source src/main.gilt {flags}".rstrip() + " --out app"
        yield "build --source FILE " + label, Build(command, PROJECT, targets, "direct" if "direct" in flags else "c")
    for entry, flags, targets in (
        ("build SOURCE --target TARGET ...", "--target web --target wasm", ("web", "wasm")),
        ("wasm module c", "--target wasm --emit module", ("wasm",)),
        ("all (native web wasm)", "--target all", tuple(PATHS)),
        ("all --emit exe (native)", "--target all --emit exe", ("native",)),
        ("all --emit module (web wasm)", "--target all --emit module", ("web", "wasm")),
    ):
        yield entry, Build(f"build {SOURCE} {flags} --out app", FILES, targets, "c")


def web_caller(role, runtime=False):
    kind, argument = ("bigint", "BigInt(i)") if role == "production" and not runtime else ("number", "i")
    return ["node", "--input-type=module", "-e",
            "import {identity} from './program.mjs';"
            f"for(let i=0;i<256;i++){{const y=identity({argument});"
            f"if(typeof y!=='{kind}')throw Error('wrong byte ABI');console.log(String(y))}}"]


def run_consumer(out, env, argv, data, timeout):
    try:
        result = subprocess.run(argv, cwd=out, env=env, input=data, text=True, capture_output=True, timeout=timeout)
    except (OSError, subprocess.TimeoutExpired) as error:
        return {"argv": argv, "exit": None, "error": str(error),
                "stdout": (getattr(error, "stdout", None) or b"").decode(errors="backslashreplace"),
                "stderr": (getattr(error, "stderr", None) or b"").decode(errors="backslashreplace")}
    return {"argv": argv, "exit": result.returncode, "stdout": result.stdout, "stderr": result.stderr}


class ConsumerFailure(ValueError):
    def __init__(self, target, result, data, timeout):
        super().__init__(f"{target} execution failed ({result['exit']}): {result['stderr']}")
        self.details = dict(result, target=target, stdin=data, timeout=timeout)


def checked_output(out, target, env, args, data, timeout):
    result = run_consumer(out, env, args, data, timeout)
    if result["exit"] != 0 or result["stderr"]:
        raise ConsumerFailure(target, result, data, timeout)
    return result["stdout"]


def execute(out, target, env, role="installed", runtime=False):
    if target == "native":
        args = ["./program"]
        data = "".join(f"0 {i}\n" for i in range(256))
    elif target == "web":
        args, data = web_caller(role, runtime), ""
    else:
        script = ("import {readFileSync} from 'node:fs';import assert from 'node:assert/strict';"
                  "const {instance}=await WebAssembly.instantiate(readFileSync('program.wasm'));"
                  "for(const x of [-1,256])assert.throws(()=>instance.exports.identity(x),WebAssembly.RuntimeError);"
                  "for(let i=0;i<256;i++) console.log(instance.exports.identity(i))")
        args = ["node", "--input-type=module", "-e", script]
        data = ""
    return checked_output(out, target, env, args, data, 30)


def stage_digest(stage):
    components = ("gilt-driver driver compiler scan pure elf lower scalar.h scalar.mjs "
                  "scalar.smt2 baseline native_io.c runtime.c project samples response report projects")
    manifest = "".join(f"{hashlib.sha256((stage / name).read_bytes()).hexdigest()}  {name}\n"
                       for name in components.split())
    return hashlib.sha256(manifest.encode()).hexdigest()


def observe(root, case, env, role="installed", boolean=None):
    out = root / "app"
    if role == "production" and "gilt.json" in case.files:
        out = out / "src/main.gilt"
    manifest = json.loads((out / "build.json").read_bytes())
    digests = {path.name: hashlib.sha256(path.read_bytes()).hexdigest()
               for path in out.iterdir() if path.name != "build.json"}
    evidence = {}
    results = {}
    if case.pinned_web:
        evidence["pinned_consumer"] = run_consumer(out, env, web_caller("production"), "", 30)
    runtime = case.command.startswith("runtime ")
    if runtime and "native" in case.targets:
        for value, _ in case.runtime_outputs:
            result = subprocess.run(["./program", value], cwd=out, env=env, stdin=subprocess.DEVNULL,
                                    capture_output=True, text=True, timeout=5)
            results[value] = [result.returncode, result.stdout, result.stderr]
    else:
        for target in case.targets:
            try:
                if boolean:
                    results[target] = boolean(out, target, env)
                elif case.pinned_web and role == "production" and target == "web":
                    results[target] = evidence["pinned_consumer"]["stdout"]
                else:
                    results[target] = execute(out, target, env, role, runtime)
            except ConsumerFailure as error:
                evidence["error"] = str(error)
                evidence["failed_consumer"] = dict(error.details, cwd=str(out.relative_to(root)))
                break
    unchanged = all((root / name).read_bytes() == text.encode() for name, text in case.files.items())
    return dict(manifest=manifest, digests=digests, results=results, unchanged=unchanged, **evidence)


def human(case):
    lines = []
    summary = "source proof: passed; certificate replay: not-run"
    if len(case.targets) > 1:
        for target in case.targets:
            backend = "javascript" if target == "web" else "c"
            startup = "not-run" if target == "wasm" else "passed"
            lines.append(f"target: {target}; backend: {backend}; startup: {startup}")
    else:
        target, = case.targets
        if target == "web":
            lines.append("backend: javascript")
        elif target == "wasm":
            lines.append("target: wasm; backend: c")
        elif case.backend == "direct":
            lines.append("backend: direct")
        summary += "; startup: " + ("not-run" if target == "wasm" else "passed")
    return "\n".join([*lines, summary + "; execution and translation validation: not-run\n"])


def shared_manifest(row, case, role):
    production = role == "production"
    runtime = case.command.startswith("runtime ")
    manifest = row.get("manifest")
    if not isinstance(manifest, dict):
        return False
    modules = runtime and "wasm" in case.targets
    expected_source = case.files[case.command.split()[1]] if runtime else IDENTITY
    if manifest.get("source_sha256") != hashlib.sha256(expected_source.encode()).hexdigest():
        return False
    if production or modules:
        try:
            if json.loads(row.get("stdout", "")) != manifest:
                return False
        except ValueError:
            return False
    elif row.get("stdout") != ("" if runtime else human(case)):
        return False
    if runtime and "--verify" in case.command.split():
        baseline = hashlib.sha256(case.files["reviewed.gilt"].encode()).hexdigest()
        proof = manifest.get("source_proof")
        if (manifest.get("baseline_sha256") != baseline or not isinstance(proof, dict)
                or proof.get("baseline_sha256") != baseline or proof.get("status") != "passed"
                or proof.get("obligations") != 2
                or (production and manifest.get("evidence_kind") != "inductive-source-proof")):
            return False
    elif runtime:
        if (manifest.get("baseline_sha256", False) is not None or
                manifest.get("source_proof", False) != (None if production or modules else {"status": "not-run"}) or
                ((production or modules) and manifest.get("evidence_kind") != "runtime-checks-only")):
            return False
    else:
        proof = manifest.get("source_proof")
        if (not isinstance(proof, dict) or proof.get("status") != "passed" or proof.get("diagnostics", []) != []
                or manifest.get("baseline_sha256") != hashlib.sha256(SHARED["trusted.json"].encode()).hexdigest()
                or manifest.get("targets") != list(case.targets) or manifest.get("certificate_replay") != "not-run"):
            return False
    artifacts = manifest.get("artifacts")
    if (manifest.get("executables_validated") is not False or not isinstance(artifacts, list)
            or len(artifacts) != len(case.targets) or not all(isinstance(a, dict) for a in artifacts)):
        return False
    for target in case.targets:
        artifact = next((a for a in artifacts if a.get("target") == target), {})
        path = PATHS[target]
        backend = "javascript" if target == "web" else case.backend
        if target == "wasm" and production:
            backend = "wasm"
        abi = artifact.get("abi")
        if (artifact.get("path") != path or artifact.get("sha256") != row["digests"][path]
                or artifact.get("backend") != backend or artifact.get("execution") != "not-run"
                or artifact.get("translation_validation") != "not-run"
                or (backend == "javascript" and abi != ("gilt-js-v2" if modules else "es-module"))
                or (target == "wasm" and abi != ("gilt-wasm-v1" if modules else "wasm"))
                or (backend == "direct" and abi != "x86_64-linux")
                or (target == "native" and backend == "c" and not (isinstance(abi, str) and abi.startswith("x86_64-") and "linux" in abi))
                or (not runtime and artifact.get("certificate_replay") != "not-run")
                or (not production and (artifact.get("runtime_checks") != "enabled" or
                                        artifact.get("startup") != ("passed" if target == "web" else "not-run")))):
            return False
    return True


def pinned_matches(row):
    return row.get("pinned_consumer") == {
        "argv": web_caller("production"), "exit": 0, "stdout": OUTPUT, "stderr": ""}


def runtime_failure(results, outputs=INCREMENT):
    for value, expected in outputs:
        actual = results.get(value)
        if expected is None:
            if not isinstance(actual, list) or actual[:2] != [2, ""]:
                return f"input {value}: expected exit 2 without output, actual {actual!r}"
            continue
        if actual != [0, expected, ""]:
            if isinstance(actual, list) and len(actual) == 3 and actual[0] == 0 and actual[2] == "":
                return f"input {value}: expected {expected!r}, actual {actual[1]!r}"
            return f"input {value}: expected successful output {expected!r}, actual {actual!r}"


def matches(row, case, role="installed"):
    if case.pinned_web and role == "production" and not pinned_matches(row):
        return False
    runtime = case.command.startswith("runtime ")
    stderr = "targets: "+",".join(case.targets)+"\n" if role == "production" and not runtime else ""
    if row.get("exit") != 0 or row.get("stderr") != stderr or row.get("unchanged") is not True:
        return False
    if runtime and "native" in case.targets:
        if runtime_failure(row.get("results", {}), case.runtime_outputs):
            return False
    elif row.get("results") != dict.fromkeys(case.targets, OUTPUT):
        return False
    paths = {PATHS[t] for t in case.targets}
    if "native" in case.targets and case.backend == "c" and (not runtime or role == "production"):
        paths.add("program.c")
        if role == "production":
            paths.add("compiler.log")
    if set(row.get("digests", {})) != paths:
        return False
    if runtime or role == "production":
        return shared_manifest(row, case, role)
    if not isinstance(row.get("stage_sha256"), str) or len(row["stage_sha256"]) != 64:
        return False
    hashes = {name: hashlib.sha256(text.encode()).hexdigest() for name, text in case.files.items()}
    baseline = next(name for name in hashes if name.startswith(("trusted.", "contracts.")))
    idle = {"execution": "not-run", "certificate_replay": "not-run", "translation_validation": "not-run"}
    expected = idle | {"source_proof": {"status": "passed"}, "executables_validated": False,
                       "compiler_sha256": row["stage_sha256"],
                       "source_sha256": hashlib.sha256(IDENTITY.encode()).hexdigest(),
                       "baseline_sha256": hashes[baseline], "artifacts": []}
    for target in case.targets:
        path = PATHS[target]
        artifact = idle | {"target": target, "path": path, "sha256": row["digests"][path],
                           "backend": "javascript" if target == "web" else case.backend,
                           "startup": "not-run" if target == "wasm" else "passed"}
        if target != "native":
            artifact.update(emit="module", abi="gilt-js-v2" if target == "web" else "gilt-wasm-v1")
        elif case.backend == "direct":
            artifact["abi"] = "x86_64-linux"
        expected["artifacts"].append(artifact)
    if "gilt.json" in hashes:
        main = "src/main.gilt"
        expected["project_inputs"] = [{"path": name, "sha256": hashes[name]}
                                      for name in ("gilt.json", "contracts.json", main, "expected.gilt")]
        expected["verification"] = {
            "schema_version": 2, "command": "verify", "event": "summary", "status": "passed",
            "exit": 0, "rerun": ["gilt", "verify"] + (["--json"] if case.command.endswith(" --json") else []),
            "results": [
                {"phase": "scope", "id": "project", "status": "selected"},
                {"phase": "source", "id": main, "status": "selected"},
                *({"phase": phase, "id": main, "status": "passed"} for phase in ("fmt", "types", "lint")),
                {"phase": "test", "id": main, "status": "passed", "count": 0},
                {"phase": "trusted-example", "id": main + "::typical", "status": "passed"},
                {"phase": "function", "id": main + "::identity", "status": "verified"},
                {"phase": "proof", "id": main, "status": "passed"},
            ]}
        if "--trusted-ref" in case.command.split():
            expected["verification"]["results"].insert(0, TREE)
            expected["verification"]["rerun"][2:2] = ["--trusted-ref", "HEAD^"]
    canonical = json.dumps(expected, sort_keys=True)
    if json.dumps(row.get("manifest"), sort_keys=True) != canonical:
        return False
    if not case.command.endswith(" --json"):
        return row.get("stdout") == human(case)
    try:
        return json.dumps(json.loads(row.get("stdout", "")), sort_keys=True) == canonical
    except ValueError:
        return False
