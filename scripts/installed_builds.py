from dataclasses import dataclass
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


@dataclass(frozen=True)
class Build:
    command: str
    files: dict
    targets: tuple
    backend: str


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


def execute(out, target, env, role="installed"):
    if target == "native":
        args = ["./program"]
        data = "".join(f"0 {i}\n" for i in range(256))
    else:
        kind, argument = ("bigint", "BigInt(i)") if role == "production" else ("number", "i")
        script = ("import {identity} from './program.mjs';"
                  f"for(let i=0;i<256;i++){{const y=identity({argument});"
                  f"if(typeof y!=='{kind}')throw Error('wrong byte ABI');console.log(String(y))}}" if target == "web" else
                  "import {readFileSync} from 'node:fs';"
                  "const {instance}=await WebAssembly.instantiate(readFileSync('program.wasm'));"
                  "for(let i=0;i<256;i++) console.log(instance.exports.identity(i))")
        args = ["node", "--input-type=module", "-e", script]
        data = ""
    result = subprocess.run(args, cwd=out, env=env, input=data, text=True, capture_output=True, timeout=30)
    if result.returncode or result.stderr:
        raise ValueError(f"{target} execution failed ({result.returncode}): {result.stderr}")
    return result.stdout


def observe(root, case, env, role="installed"):
    out = root / "app"
    manifest = json.loads((out / "build.json").read_bytes())
    digests = {path.name: hashlib.sha256(path.read_bytes()).hexdigest()
               for path in out.iterdir() if path.name != "build.json"}
    results = {target: execute(out, target, env, role) for target in case.targets}
    unchanged = all((root / name).read_bytes() == text.encode() for name, text in case.files.items())
    return dict(manifest=manifest, digests=digests, results=results, unchanged=unchanged)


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


def matches(row, case):
    if row.get("exit") != 0 or row.get("stderr") != "" or row.get("unchanged") is not True:
        return False
    if row.get("results") != dict.fromkeys(case.targets, OUTPUT):
        return False
    paths = {PATHS[t] for t in case.targets}
    if "native" in case.targets and case.backend == "c":
        paths.add("program.c")
    if set(row.get("digests", {})) != paths:
        return False
    hashes = {name: hashlib.sha256(text.encode()).hexdigest() for name, text in case.files.items()}
    baseline = next(name for name in hashes if name.startswith(("trusted.", "contracts.")))
    idle = {"execution": "not-run", "certificate_replay": "not-run", "translation_validation": "not-run"}
    expected = idle | {"source_proof": {"status": "passed"}, "executables_validated": False,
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
