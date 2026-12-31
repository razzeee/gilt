from dataclasses import dataclass
import hashlib
from itertools import product
import json
from pathlib import Path
import shutil
import subprocess

import installed_builds as builds


INTEGER_REPLAY = ("invalid [unsupported-proof]: unsupported function: "
                  "expected call-free Boolean expressions within replay limits")


@dataclass(frozen=True)
class Required(builds.Build):
    outcome: str
    producer: str


def digest(text):
    return hashlib.sha256(text.encode()).hexdigest()


def boolean(producer):
    files = {name: text.replace("u8", "bool") for name, text in builds.SHARED.items()}
    prefix = ("; proof-pure-unsigned-v2: identity\n(set-logic ALL)\n(set-option :timeout 5000)\n"
              "(declare-const p0 Bool)\n\n(assert true)\n")
    terms = ["p0", "true", "v0", "true", "p0", "true", "(= v2 v4)", "v6", "(and v3 v5)",
             "(and true (=> true v8))", "(and true v7)"]
    obligation = {
        "function": "identity", "schema_version": 1, "fragment": "boolean", "proof_mode": "inline",
        "semantics": "proof-pure-unsigned-v2", "producer_sha256": producer,
        "source_sha256": digest(files["identity.gilt"]), "baseline_sha256": digest(files["trusted.json"]),
        "admission": prefix+"(assert (and true true))\n(check-sat)\n",
        "violation": prefix+"".join(f"(define-fun v{i} () Bool {term})\n" for i, term in enumerate(terms))
        +"(assert (or (not true) (and true (not (and v1 v9 v10)))))\n(check-sat)\n"}
    files["proof.json"] = json.dumps({"format": "boolean-split-v1", "obligation": obligation,
                                     "witness": [False], "steps": ["0", "1", ""]})
    return files


def cases(producer):
    valid = boolean(producer)
    altered = valid | {"proof.json": valid["proof.json"].replace('["0", "1", ""]', '["1", "1", ""]')}
    byte = builds.SHARED | {"proof.json": valid["proof.json"]}
    replay = " --require-replay FILE"
    validation = " --require-translation-validation"
    def controls(multi, certificate, translation, repeated=False):
        flags = " --target native --target web" if multi else " --target native --target native" if repeated else ""
        flags += " --backend direct" if translation else ""
        flags += certificate.replace("FILE", "proof.json").replace(" N", " 9000")
        flags += translation.replace(" N", " 8000")
        targets = ("native", "web") if multi else ("native",)

        def case(outcome, files, options=flags):
            return Required(builds.BUILD+options+" --out app", files | {"previous/program": "old"},
                            targets, "direct" if translation else "c", outcome, producer)

        steps = []
        if multi and translation:
            steps.append(case("multiple", valid if certificate else builds.SHARED))
            if certificate:
                steps.append(case("multiple", byte))
            if "8000" in flags:
                steps.append(case("multiple", valid if certificate else builds.SHARED, flags.replace("8000", "0")))
            steps.extend(controls(False, certificate, translation, repeated=True))
            if certificate:
                steps.extend(controls(True, certificate, ""))
        else:
            if certificate:
                steps.append(case("invalid", altered))
                if "9000" in flags:
                    steps.append(case("expired", valid, flags.replace("9000", "0")))
            if translation and "8000" in flags:
                steps.append(case("deadline", valid if certificate else builds.SHARED, flags.replace("8000", "0")))
            if certificate and translation:
                steps.extend([case("unsupported", valid), case("integer", byte)])
            elif certificate:
                steps.append(case("replay", valid))
            else:
                constant = {name: text.replace("result == x", "result == 213").replace("    x\n", "    213\n")
                            for name, text in builds.SHARED.items()}
                steps.append(case("fault", constant))
                steps.append(case("translation", builds.SHARED))
        return steps

    for multi, certificate, translation in product((False, True), ("", replay, replay+" --replay-timeout-ms N"),
                                                     ("", validation, validation+" --translation-timeout-ms N")):
        if certificate or translation:
            prefix = "build FILE" + (" --target TARGET ..." if multi else "")
            yield prefix+certificate+translation, ("production", controls(multi, certificate, translation))
    stale = valid | {"identity.gilt": valid["identity.gilt"].replace("    x\n", "    !!x\n")}
    yield "stale or invalid replay", ("rejections", [
        Required(builds.BUILD+" --require-replay proof.json --out app", files, ("native",), "c", outcome, producer)
        for outcome, files in (("stale", stale), ("truncated", valid | {"proof.json": "{"}))])
    yield "unsupported or incomplete required translation", ("rejections", [
        Required(builds.BUILD+" --target web"+validation+" --out app", builds.SHARED, ("web",), "c", "web", producer),
        Required(builds.BUILD+" --backend direct"+validation+" --translation-timeout-ms 0 --out app",
                 builds.SHARED, ("native",), "direct", "deadline", producer)])


def run_boolean(out, target, env):
    if target == "native":
        args, data = ["./program"], "0 0\n0 1\n"
    else:
        args = ["node", "--input-type=module", "-e",
                "import {identity} from './program.mjs';for(const x of [false,true]){"
                "const y=identity(x);if(typeof y!=='boolean')throw Error();console.log(+y)}"]
        data = ""
    return builds.checked_output(out, target, env, args, data, 10)


def faulty_emitter(tool, root, inputs):
    stage = root / "faulty"
    stage.mkdir()
    inputs["stage_copies"] = {}
    for path in Path(tool).parent.iterdir():
        if path.is_file() and (path.name != "gilt" or path == Path(tool)):
            target = stage / ("elf.original" if path.name == "elf" else path.name)
            shutil.copy(path, target)
            inputs["stage_copies"][str(target.relative_to(root))] = path.name
    emitter = stage / "elf"
    emitter.write_text("""#!/usr/bin/env python3
from pathlib import Path
import subprocess, sys
image = subprocess.check_output([Path(__file__).with_name("elf.original"), *sys.argv[1:]], close_fds=False)
instruction = bytes.fromhex("b8 d5 00 00 00")
if image.count(instruction) != 1:
    sys.exit(2)
sys.stdout.buffer.write(image.replace(instruction, bytes.fromhex("b8 d4 00 00 00")))
""")
    emitter.chmod(0o700)
    inputs["files"]["faulty/elf"] = emitter.read_text()
    inputs["modes"] = {"faulty/elf": 0o700}
    return "./faulty/" + Path(tool).name


def fault_control(tool, root, env):
    subprocess.run([str(tool), *builds.BUILD.split(), "--backend", "direct", "--out", "original"],
                   cwd=root, env=env, capture_output=True, timeout=60, check=True)
    image = (root / "original/program").read_bytes()
    instruction = bytes.fromhex("b8 d5 00 00 00")
    if image.count(instruction) != 1:
        raise ValueError("expected a single constant return")
    (root / "faulty").write_bytes(image.replace(instruction, bytes.fromhex("b8 d4 00 00 00")))


def failure(row, case, production):
    if row.get("unchanged") is not True:
        return False
    kind = case.outcome
    error = row.get("stderr", "")
    output = row.get("stdout", "")
    if kind == "fault":
        if production:
            if row.get("exit") != 1 or error:
                return False
            data = json.loads(output)
        else:
            if row.get("exit") != 2 or output or not error.startswith("gilt: translation validation failed\n"):
                return False
            data = json.loads(error.split("\n", 1)[1])
        return (data["translation_validation"] == "failed" and data["source_sha256"] == digest(case.files["identity.gilt"])
                and (data["input"], data["expected"], data["actual"]) == (0, 213, "212\n"))
    if not production:
        if output != "":
            return False
        if kind in ("multiple", "web"):
            return (row.get("exit") == 2 and error == "gilt: invalid [unsupported-proof]: "
                    "translation validation requires one native direct executable\n")
        if kind == "deadline":
            return row.get("exit") == 2 and error == "gilt: incomplete [proof-incomplete]: translation validation timed out\n"
        if kind == "unsupported":
            header, _, checker = error.partition("\n")
            if (row.get("exit") != 2 or header != "gilt: invalid [unsupported-proof]: "
                    "translation validation requires one u8 input and a matching result"):
                return False
            data = json.loads(checker)
            return (data["translation_validation"] == "unsupported" and data["inputs_checked"] == 0
                    and data["source_sha256"] == digest(case.files["identity.gilt"]))
        message = {"invalid": "invalid proof steps", "stale": "obligation mismatch: source_sha256",
                   "expired": "incomplete [proof-incomplete]: certificate replay timed out",
                   "truncated": "invalid or incomplete certificate", "integer": INTEGER_REPLAY}[kind]
        return row.get("exit") == 1 and error == "gilt obligation: "+message+"\n"
    if "gilt.json" in case.files:
        summary = json.loads(output)
        replay, = [r for r in summary["results"] if r["phase"] == "certificate-replay"]
        message = "missing or incorrect split premises at step 2"
        return (kind == "invalid" and row["exit"] == summary["exit"] == 1 and summary["status"] == "failed"
                and replay["id"] == "src/main.gilt" and replay["status"] == "failed"
                and replay["evidence"]["certificate_sha256"] == digest(case.files["proof.json"])
                and message in replay["evidence"]["error"] and message in error)
    if kind == "multiple":
        reason = "unsupported target native,web with --backend direct"
        if "--require-replay" in case.command:
            data = json.loads(output)
            if data["error"] != reason or data["certificate_replay"] != "not-run" or data["source_proof"]["status"] != "not-run":
                return False
        elif output != "":
            return False
        return row.get("exit") == 2 and error.endswith("gilt: "+reason+"\n")
    data = json.loads(output)
    if (row.get("exit") != 1 or data["source_proof"]["status"] != "passed"
            or data["source_sha256"] != digest(case.files["identity.gilt"])
            or data["baseline_sha256"] != digest(case.files["trusted.json"])
            or data["targets"] != list(case.targets) or data["executables_validated"] is not False
            or not error.startswith("targets: "+",".join(case.targets)+"\n")):
        return False
    if kind in ("deadline", "unsupported", "web"):
        replay = "--require-replay" in case.command
        expected = "timed-out" if kind == "deadline" and not replay else "unsupported"
        artifact, = data["artifacts"]
        return (artifact["translation_validation"] == expected and artifact["inputs_checked"] == 0
                and data["certificate_replay"] == ("passed" if replay else "not-run"))
    message = {"invalid": "missing or incorrect split premises at step 2", "stale": "source_sha256",
               "expired": "certificate replay timed out", "truncated": "EOF while parsing an object",
               "integer": "expected only Boolean expressions without calls"}[kind]
    return (data["certificate_replay"] == "failed" and data["replay"]["status"] == "failed"
            and message in data["replay"]["error"] and message in error)


def matches(row, case, role):
    production = role == "production"
    try:
        if case.outcome not in ("translation", "replay"):
            return failure(row, case, production)
        replay = case.outcome == "replay"
        report = row["manifest"]
        validation = "not-run" if replay else "passed"
        if (report["compiler_sha256"] != (case.producer if production else row["stage_sha256"])
                or report.get("translation_validation", validation if production else None) != validation):
            return False
        project = "gilt.json" in case.files
        if project:
            source = case.files["src/main.gilt"]
            contract = json.loads(case.files["contracts.json"])["src/main.gilt"]
            baseline = json.dumps(contract, sort_keys=True, separators=(",", ":"))
        else:
            source, baseline = case.files["identity.gilt"], case.files["trusted.json"]
        paths = {builds.PATHS[t] for t in case.targets}
        if replay:
            paths.add("program.c")
            if production:
                paths.add("compiler.log")
        if (row["exit"] != 0 or row["unchanged"] is not True or set(row["digests"]) != paths
                or row["results"] != dict.fromkeys(case.targets, "0\n1\n" if replay else builds.OUTPUT)
                or report["source_sha256"] != digest(source)
                or report["baseline_sha256"] != digest(baseline)
                or report["source_proof"]["status"] != "passed" or report["executables_validated"] != (not replay)
                or report["certificate_replay"] != ("passed" if replay else "not-run")):
            return False
        if production and project:
            summary = json.loads(row["stdout"])
            replayed, = [r for r in summary["results"] if r["phase"] == "certificate-replay"]
            if (summary["status"] != "passed" or summary["exit"] != 0 or summary["command"] != "build"
                    or replayed["id"] != "src/main.gilt" or replayed["status"] != "passed"
                    or replayed["evidence"] != report["replay"] or "certificate replay: passed" not in row["stderr"]):
                return False
        elif production:
            if (json.loads(row["stdout"]) != report or report["targets"] != list(case.targets)
                    or not row["stderr"].startswith("targets: "+",".join(case.targets)+"\n")
                    or (replay and "certificate replay: passed" not in row["stderr"])):
                return False
        else:
            if project and (report["verification"]["status"] != "passed" or report["project_inputs"] != [
                    {"path": name, "sha256": digest(case.files[name])}
                    for name in ("gilt.json", "contracts.json", "src/main.gilt", "expected.gilt")]):
                return False
            human = builds.human(case)
            if replay:
                human = human.replace("replay: not-run", "replay: passed")
            else:
                human = human.replace("execution and translation validation: not-run",
                                      "execution: not-run; translation validation: passed (256 u8 inputs)")
            if row["stdout"] != human or row["stderr"] != "":
                return False
        if replay:
            evidence = report["replay"]
            if (evidence["function"] != "identity" or evidence["checker"] != "boolean-split-v1"
                    or evidence["status"] != "replayed" or evidence["compiler_sha256"] != case.producer
                    or evidence["limits"]["timeout_ms"] != (9000 if "9000" in case.command else 10000)
                    or evidence["certificate_sha256"] != digest(case.files["proof.json"])
                    or any(evidence[key] != report[key] for key in ("source_sha256", "baseline_sha256", "certificate_replay"))):
                return False
        if len(report["artifacts"]) != len(case.targets):
            return False
        for target in case.targets:
            artifact = next(a for a in report["artifacts"] if a["target"] == target)
            path = builds.PATHS[target]
            if (artifact["path"] != path or artifact["sha256"] != row["digests"][path]
                    or artifact["backend"] != ("javascript" if target == "web" else case.backend)
                    or artifact["certificate_replay"] != report["certificate_replay"] or artifact["execution"] != "not-run"
                    or artifact["translation_validation"] != validation
                    or (not production and artifact["startup"] != "passed")
                    or (target == "web" and artifact["abi"] != ("es-module" if production else "gilt-js-v2"))):
                return False
            if not replay and (artifact["inputs_checked"] != 256 or artifact["translation_checker"] != "linux-x86-64-u8-v1"
                               or artifact["translation_timeout_ms"] != (8000 if "8000" in case.command else None if production else 10000)
                               or "Linux x86-64 instruction decoder" not in artifact["translation_trust"]):
                return False
        return True
    except (ValueError, KeyError, TypeError, StopIteration, AttributeError):
        return False
