import hashlib
from pathlib import Path
import subprocess
import tarfile
import tempfile
import tomllib

from linux_manifest import GPL3_SHA256, check_archive, digest, runtime
from linux_notices import strict_json
from release_policy import Candidate, Result, Review
from trial_inputs import TOOLS, check_runtime
from trial_source import ROOT, sources


INVENTORY = ROOT / "docs/trial-inventory.json"


def authenticate(raw, reviewer, signers, signature):
    verification = subprocess.run(
        ["ssh-keygen", "-Y", "verify", "-n", "gilt-redistribution-approved-v1",
         "-I", reviewer, "-f", signers, "-s", signature], input=raw, capture_output=True)
    if verification.returncode:
        raise ValueError(f"invalid redistribution approval by {reviewer}")
    scope = strict_json(raw)
    if (scope["grant"] != "Cargo.toml:package.license" or scope["license"] != "GPL-3.0-only"
            or scope["unresolved"] != [] or scope["notices"] != {"LICENSE": GPL3_SHA256}
            or not scope["terms"].strip() or not scope["obligations"].strip()):
        raise ValueError("unresolved redistribution grant, terms or notices")
    return Review(reviewer, "approved", hashlib.sha256(raw).hexdigest())


def require_transfer(policy, trial, source, matching_source, reviewer, signers, signature):
    raw = INVENTORY.read_bytes()
    review = authenticate(raw, reviewer, signers, signature)
    scope = strict_json(raw)
    root, files = sources(trial)
    manifest = strict_json(files["trial.json"])
    check_runtime(manifest["runtime"])
    candidate = Candidate(manifest["version"], manifest["revision"], manifest["host"],
                          manifest["archive_sha256"], digest(source),
                          hashlib.sha256(files["trial.json"]).hexdigest(), review.inventory_sha256)
    grant = subprocess.check_output(
        ["git", "--no-replace-objects", "show", f"{candidate.revision}:Cargo.toml"], cwd=ROOT)
    if tomllib.loads(grant.decode())["package"]["license"] != scope["license"]:
        raise ValueError("project grant differs from inventory")
    if (scope["component"] != manifest["name"] or scope["version"] != candidate.version
            or scope["host"] != candidate.target or scope["host_tools"] != manifest["toolchain"]
            or scope["host_runtime"] != manifest["runtime"] or scope["bundled_dependencies"] != []
            or scope["executables"] != sorted(TOOLS)):
        raise ValueError("component or dependency outside reviewed inventory")
    shared = {name: name for name in scope["shared"]}
    shared.update({Path(name).name: name for name in scope["flattened"]})
    if set(files) != set(shared.values()) | set(scope["source_only"]):
        raise ValueError("unreviewed source contents")
    check_archive(source, Path(root), {
        name: dict(type="file", mode=0o755 if name == "bootstrap/gilt" else 0o644,
                   size=len(data), sha256=hashlib.sha256(data).hexdigest())
        for name, data in files.items()
    })
    entries = manifest["entries"]
    if (set(entries) != set(shared) | TOOLS | {"examples"}
            or entries["examples"] != dict(type="directory", mode=0o755, size=0)):
        raise ValueError("unreviewed binary contents")
    for name, path in shared.items():
        data = files[path]
        if name == "native_io.c":
            data += (scope["native_io_suffix"].encode()
                     + files["src/native_strings.h"] + files["src/native_strings.c"])
        if entries[name]["sha256"] != hashlib.sha256(data).hexdigest():
            raise ValueError(f"{name}: differs from source")
    floors = []
    with tempfile.TemporaryDirectory() as work, tarfile.open(trial, "r:gz") as archive:
        for name in sorted(TOOLS):
            tool = Path(work) / name
            tool.write_bytes(archive.extractfile(f"{trial.name.removesuffix('.tar.gz')}/{name}").read())
            linked = runtime(tool, candidate.target)
            floors.append(linked["glibc_min"])
            if linked["libraries"] != scope["host_runtime"]["libraries"]:
                raise ValueError(f"{name}: unreviewed linked dependency")
    if max(floors, key=lambda v: tuple(map(int, v.split(".")))) != scope["host_runtime"]["glibc_required"]:
        raise ValueError("unreviewed glibc requirement")
    result = Result("inventory", candidate, policy.workflow, "passed")
    policy.require_distribution(candidate, review, {"inventory": result, "matching_source": matching_source})
    return result
