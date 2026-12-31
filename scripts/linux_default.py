import argparse
import base64
import hashlib
import json
from pathlib import Path
import re
import signal
import subprocess

import compare_installed as comparison


DRIVERS = ("c", "direct")
ARTIFACTS = ("bootstrap", "check", "clean_trial", *DRIVERS)
FAULT_EMITTER_SHA256 = "52347e9814fab8795fec2d6686959dc6be4c483dac29de03e0e58b057f29b26f"


def valid_digest(value):
    return isinstance(value, str) and re.fullmatch("[0-9a-f]{64}", value) is not None


def absolute(path):
    return (isinstance(path, str) and path.startswith("/") and not path.startswith("//")
            and "\0" not in path and ".." not in Path(path).parts and str(Path(path)) == path)


def unique_fields(pairs):
    fields = dict(pairs)
    if len(fields) != len(pairs):
        raise ValueError("Duplicate JSON field")
    return fields


def invalid_number(value):
    raise ValueError(f"Invalid JSON number: {value}")


def parse_json(raw):
    return json.loads(raw, object_pairs_hook=unique_fields, parse_constant=invalid_number)


def artifact_blockers(directory, record, revision, archive_sha256, reports=None):
    blockers = {}
    if set(record) != {"revision", "host", "archive_sha256", "results"}:
        blockers["record"] = "Unexpected or missing release fields"
    for field, expected in (("revision", revision), ("host", "x86_64-unknown-linux-gnu"),
                            ("archive_sha256", archive_sha256)):
        if record.get(field) != expected:
            blockers[field] = f"Expected {expected}"
    results = record.get("results", {})
    if set(results) - set(ARTIFACTS):
        blockers["results"] = "Unexpected release results"
    seen = {}
    for name in ARTIFACTS:
        result = results.get(name, {})
        fields = {"status", "sha256"}
        if name in DRIVERS:
            fields.update(("backend", "driver", "stage_sha256", "shell_absent"))
        if not isinstance(result, dict) or result.get("status") != "passed" or set(result) != fields:
            blockers[name] = "Missing, failed or skipped result"
            continue
        if name in DRIVERS:
            driver = result["driver"]
            if (result["backend"] != name or result["shell_absent"] is not True
                    or not absolute(driver) or Path(driver).name != "gilt-driver"
                    or not valid_digest(result["stage_sha256"])):
                blockers[name] = "Invalid relocated stage record"
            else:
                for key in ("driver", "stage_sha256"):
                    if result[key] in seen:
                        blockers[name] = f"Reused {key} from {seen[result[key]]}"
                    seen[result[key]] = name
        path = directory / (name + (".json" if name in DRIVERS else ".log"))
        try:
            if reports is not None and name in DRIVERS:
                digest = hashlib.sha256(reports.get(name, b"")).hexdigest()
            else:
                with path.open("rb") as artifact:
                    digest = hashlib.file_digest(artifact, "sha256").hexdigest()
            if digest == hashlib.sha256(b"").hexdigest() or result["sha256"] != digest:
                blockers[name] = "Empty or stale artifact"
        except OSError as error:
            blockers[name] = str(error)
            continue
        if digest in seen:
            blockers[name] = f"Reused artifact from {seen[digest]}"
        seen[digest] = name
    return blockers


def check_process(row, argv, extra=()):
    if (set(row) != {"argv", "exit", "stdout", "stderr", *extra}
            or row["argv"] != argv or type(row["exit"]) is not int
            or not isinstance(row["stdout"], str) or not isinstance(row["stderr"], str)):
        raise ValueError(f"Invalid process result: {argv}")


def fault_inputs(inputs, tool, binary):
    if tool == "production":
        image = inputs["files_base64"]["faulty"]
        mode = inputs["modes"]["faulty"]
        if (type(mode) is not int or not 0 < mode <= 0o777
                or b"\xb8\xd4\0\0\0" not in base64.b64decode(image, validate=True)):
            raise ValueError("Invalid production fault control")
        return {"files_base64": {"faulty": image}, "modes": {"faulty": mode}}
    copies = inputs["stage_copies"]
    emitter = inputs["files"]["faulty/elf"]
    if (binary != "./faulty/gilt-driver" or not {"elf", "driver", "compiler", "gilt-driver"} <= set(copies.values())
            or any(not name or Path(name).name != name or name in ("..", "gilt") for name in copies.values())
            or hashlib.sha256(emitter.encode()).hexdigest() != FAULT_EMITTER_SHA256):
        raise ValueError("Invalid installed fault control")
    return {"stage_copies": {"faulty/elf.original" if name == "elf" else f"faulty/{name}": name
                             for name in copies.values()},
            "modes": {"faulty/elf": 0o700}}


def workflow_binary(row, step, tool, stages, parent):
    workflows = comparison.installed_workflows
    inputs = row.get("input")
    if not isinstance(inputs, dict) or not isinstance(inputs.get("env"), dict):
        raise ValueError("Missing workflow inputs")
    env = inputs["env"]
    root = env.get("HOME")
    if (not absolute(root) or env.get("TMPDIR") != root or env.get("LC_ALL") != "C"
            or "PATH" not in env or not all(isinstance(v, str) for v in env.values())):
        raise ValueError("Invalid workflow environment")
    binary = row["argv"][0]
    if isinstance(step, workflows.Rebuild):
        if step.command.endswith("--backend direct") and env.get("CC") != f"{root}/absent-cc":
            raise ValueError("Direct rebuild requires CC to point to absent-cc in the workflow directory")
        if (set(row) != {"argv", "input", "generations", "first_removed", "relocated"}
                or set(inputs) != ({"files", "env", "previous_sha256"} if "previous" in step.command
                                   else {"files", "env"})
                or inputs["files"] != {"identity.gilt": comparison.installed_builds.IDENTITY}
                or ("previous" in step.command and not valid_digest(inputs.get("previous_sha256")))):
            raise ValueError("Invalid rebuild")
        for generation, path in zip(row["generations"], (binary, f"{root}/first/gilt-driver"), strict=True):
            check_process(generation, [path, *generation["argv"][1:]], {"files"})
            if not all(map(valid_digest, generation["files"].values())):
                raise ValueError("Invalid generation digest")
        check_process(row["relocated"], [f"{root}/moved/gilt-driver", "check", "identity.gilt"])
        return binary
    files = dict(step.files)
    extra = {"input"}
    expected = {"env": env, "files": files, "edits": [
        {"files": {"a.gilt": text}, "stdin": "[0]\n"} for text in getattr(step, "edits", ())]}
    if parent:
        expected["parent"] = comparison.installed_builds.PROJECT
    overrides = getattr(step, "reference_env", {}) if tool == "production" else {}
    if any(env.get(k) != v for k, v in (overrides or step.env).items()):
        raise ValueError("Inconsistent workflow environment")
    if isinstance(step, workflows.Step):
        if step.code == -signal.SIGTERM:
            extra.add("web_started")
            interpreter, _, body = inputs["files"]["node"].partition("\n")
            if (not interpreter.startswith("#!") or not absolute(interpreter[2:])
                    or not env["PATH"].startswith(root + ":")
                    or body != ('import os, signal, sys\n'
                                'if "identity" in sys.stdin.read():\n'
                                '    open("web-started", "x").close()\n'
                                '    os.kill(os.getppid(), signal.SIGTERM)\n')):
                raise ValueError("Invalid interruption probe")
            files["node"] = interpreter + "\n" + body
        if step.unchanged:
            extra.add("unchanged")
        if step.written:
            extra.add("written")
        if step.retry is not workflows.Retry.UNCHECKED:
            extra.add("retry")
    else:
        extra.add("unchanged")
        if isinstance(step, workflows.installed_gates.Required):
            expected["outcome"] = step.outcome
            if env.get("GILT_REPLAY_PRODUCER_SHA256") != step.producer:
                raise ValueError("Inconsistent replay producer")
            if step.outcome == "fault":
                expected.update(fault_inputs(inputs, tool, binary))
                if tool == "installed":
                    files["faulty/elf"] = inputs["files"]["faulty/elf"]
                    binary = None
        if tool == "installed" and step.command.startswith("build ") and (
                not isinstance(step, workflows.installed_gates.Required) or step.outcome in ("translation", "replay")):
            extra.add("stage_sha256")
            if not valid_digest(row.get("stage_sha256")):
                raise ValueError("Missing installed stage digest")
            stages.add(row["stage_sha256"])
        if row.get("exit") == 0:
            extra.update(("manifest", "digests", "results"))
            if tool == "installed" and step.command.startswith("build "):
                compiler = row.get("manifest", {}).get("compiler_sha256")
                if not valid_digest(compiler):
                    raise ValueError("Build manifest does not identify the installed stage")
                stages.add(compiler)
            if not all(map(valid_digest, row["digests"].values())):
                raise ValueError("Invalid build digest")
        if step.pinned_web:
            extra.add("pinned_consumer")
            check_process(row.get("pinned_consumer", {}),
                          comparison.installed_builds.web_caller("production"))
    if inputs != expected:
        raise ValueError("Inconsistent workflow inputs")
    check_process(row, [row["argv"][0], *workflows.command_for(step, tool).split()], extra)
    if row["stdout"].lstrip().startswith(("{", "[")):
        if step.command.endswith(" --jsonl") or getattr(step, "edits", ()):
            for line in row["stdout"].splitlines():
                parse_json(line)
        else:
            parse_json(row["stdout"])
    return binary


class StageMismatch(ValueError):
    def __init__(self, gaps):
        super().__init__("Comparison does not identify the recorded stage")
        self.gaps = gaps


def comparison_gaps(report, digest, route=None):
    for field, expected in (("production_revision", comparison.REVISION),
                            ("production_sha256", digest), ("input", comparison.SOURCE)):
        if report.get(field) != expected:
            raise ValueError(f"Missing or stale {field}")
    cases, workflows = report["cases"], report["workflows"]
    binaries = {"installed": set(), "production": set()}
    stages = set()
    for command, case in cases.items():
        if set(case) != {"status", "installed", "production"} or case["status"] != "passing":
            raise ValueError(f"Failed or incomplete case: {command}")
        for tool in ("installed", "production"):
            row = case[tool]
            parse_json(row["stdout"])
            if (set(row) != {"argv", "exit", "stdout", "stderr", "matches"}
                    or row["matches"] is not True or type(row["exit"]) is not int
                    or not comparison.matches(row, command, *comparison.CHECKS[command])):
                raise ValueError(f"{tool} failed: {command}")
            binaries[tool].add(row["argv"][0])
    reviewed = comparison.installed_workflows.reviewed(digest)
    for entry, results in workflows.items():
        group, steps = reviewed[entry]
        if set(results) != set(comparison.installed_workflows.tools(group)):
            raise ValueError(f"Incomplete comparison: {entry}")
        for tool, rows in results.items():
            initialized = False
            for step, row in zip(steps, rows, strict=True):
                parent = not initialized and "--trusted-ref HEAD^" in step.command
                initialized |= parent
                binary = workflow_binary(row, step, tool, stages, parent)
                if isinstance(step, comparison.installed_workflows.installed_gates.Required):
                    binaries["production"].add(row["input"]["env"]["GILT_TRANSLATION_CHECKER"])
                if binary is not None:
                    binaries[tool].add(binary)
    if (binaries["production"] & binaries["installed"] or len(stages) > 1
            or any(len(paths) > 1 or not all(map(absolute, paths)) for paths in binaries.values())
            or any(Path(path).name != "gilt-driver" for path in binaries["installed"])):
        raise ValueError("Expected independent production and relocated compilers")
    audit = comparison.audit(cases, workflows, digest)
    if set(report) != {"production_revision", "production_sha256", "input", "cases", "workflows", *audit}:
        raise ValueError("Unexpected or missing comparison fields")
    for field, expected in audit.items():
        if json.dumps(report.get(field), sort_keys=True) != json.dumps(expected, sort_keys=True):
            raise ValueError(f"Stale or inconsistent {field}")
    if route is not None and (binaries["installed"] != {route["driver"]}
                              or stages != {route["stage_sha256"]} or not binaries["production"]):
        raise StageMismatch(audit["blocking"])
    return audit["blocking"]


def main():
    parser = argparse.ArgumentParser(description="List blockers for the GNU/Linux x86-64 default")
    parser.add_argument("directory", type=Path)
    parser.add_argument("--sha256", required=True, help="trusted pinned production binary digest")
    parser.add_argument("--archive-sha256", help="verified release archive digest")
    parser.add_argument("--record-sha256", help="independently trusted digest of results.json")
    args = parser.parse_args()
    if args.sha256 != comparison.PRODUCTION_SHA256:
        parser.error("production SHA-256 mismatch")
    for digest in (args.sha256, args.archive_sha256, args.record_sha256):
        if digest is not None and not valid_digest(digest):
            parser.error("expected a SHA-256 digest")
    revision = subprocess.check_output(
        ["git", "rev-parse", "--verify", "HEAD"], cwd=Path(__file__).resolve().parent,
        text=True).strip()
    blockers = {
        "inventory_review": "Review production commands, targets and rejections at the release revision",
        "dependencies": "Maintainer review of external dependencies required",
        "rollback": "Maintainer review of restoring the previous compiler required",
        "clean_hosts": "Independent clean-host evidence for both relocated stages required",
        "maintainer_decision": "Release and shell retirement decisions outstanding",
    }
    if revision != comparison.REVISION:
        blockers["revision"] = "Pinned inventory differs from the release revision"
    reports = {}
    for backend in DRIVERS:
        try:
            reports[backend] = (args.directory / f"{backend}.json").read_bytes()
        except OSError as error:
            blockers[backend] = str(error)
    routes = {}
    try:
        if not args.archive_sha256 or not args.record_sha256:
            raise ValueError("Missing trusted release archive or results digest")
        raw = (args.directory / "results.json").read_bytes()
        if hashlib.sha256(raw).hexdigest() != args.record_sha256:
            raise ValueError("Stale results.json")
        record = parse_json(raw)
        blockers.update(artifact_blockers(args.directory, record, revision, args.archive_sha256, reports))
        routes = record["results"]
    except (OSError, ValueError, TypeError, AttributeError, KeyError, RecursionError) as error:
        blockers.update(dict.fromkeys(ARTIFACTS, str(error)))
    comparisons = {}
    for backend in DRIVERS:
        try:
            report = parse_json(reports[backend])
            route = None if backend in blockers else routes[backend]
            comparisons[backend] = comparison_gaps(report, args.sha256, route)
            if route and comparisons[backend]["shell_retirement"]:
                blockers[backend] = "Runner reported passed with outstanding shell retirement checks"
        except StageMismatch as error:
            blockers[backend] = str(error)
            comparisons[backend] = error.gaps
        except (OSError, ValueError, KeyError, TypeError, IndexError, AttributeError, RecursionError) as error:
            message = f"Invalid comparison: {error}"
            blockers.setdefault(backend, message)
            comparisons.setdefault(backend, dict.fromkeys(("shell_retirement", "default_promotion"), message))
    blockers["comparisons"] = comparisons
    print(json.dumps({"decision": "NO SWITCH", "release_revision": revision,
                      "inventory_revision": comparison.REVISION, "blockers": blockers}, indent=2))
    return 1


if __name__ == "__main__":
    raise SystemExit(main())
