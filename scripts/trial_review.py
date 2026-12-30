import gzip
import hashlib
from pathlib import Path
import re
import subprocess
import tarfile
import tempfile
import tomllib
import zlib

from compiler_version import validate_version
from linux_manifest import GPL3_SHA256, check_archive, digest, runtime
from linux_notices import strict_json
from package_trial import encode
from release_policy import Candidate, Result, Review
from trial_inputs import TOOLS, check_runtime
from trial_source import ROOT, sources
from trial_stages import HOST


INVENTORY = ROOT / "docs/trial-inventory.json"


def public_output(candidate, workflow):
    version = validate_version(candidate.version)
    if (candidate.target != HOST or not re.fullmatch(r"[A-Za-z0-9-]+", workflow.publisher)
            or not re.fullmatch(r"[A-Za-z0-9-]+/[A-Za-z0-9_.-]+", workflow.repository)
            or not re.fullmatch(r"\.github/workflows/[A-Za-z0-9_.-]+\.ya?ml", workflow.path)):
        raise ValueError("invalid public trial provenance")
    receipt = dict(
        candidate=dict(version=version, revision=candidate.revision, target=HOST,
                       archive_sha256=candidate.archive_sha256, source_sha256=candidate.source_sha256,
                       manifest_sha256=candidate.manifest_sha256, inventory_sha256=candidate.inventory_sha256),
        workflow=dict(publisher=workflow.publisher, repository=workflow.repository, path=workflow.path))
    return {
        "receipt.json": encode(receipt),
        "release-notes.md": (f"# gilt {version}\n\nSelf-hosted trial for {HOST}.\n\n"
                             f"Source revision: `{candidate.revision}`.\n").encode(),
        "workflow": f"gilt {version} {HOST} {candidate.revision} {candidate.archive_sha256}\n".encode(),
    }


def require_privacy(reviewed, workflow, trial, source, output, *, private_values):
    if (not isinstance(private_values, tuple) or not private_values
            or any(not isinstance(value, bytes) or not value for value in private_values)):
        raise ValueError("privacy: missing private build values")

    def check(data):
        if any(value in data for value in private_values):
            raise ValueError("privacy: private build value in public data")

    if not isinstance(reviewed, Candidate) or output != public_output(reviewed, workflow):
        raise ValueError("privacy: unreviewed public output")
    for data in output.values():
        check(data)
    binary = f"gilt-{reviewed.version}-{HOST}.tar.gz"
    if trial.name != binary or source.name != f"gilt-{reviewed.version}-source.tar.gz":
        raise ValueError("privacy: unreviewed archive name")
    for path, expected in ((trial, reviewed.archive_sha256), (source, reviewed.source_sha256),
                           (Path(f"{trial}.json"), reviewed.manifest_sha256),
                           (INVENTORY, reviewed.inventory_sha256)):
        try:
            if path.is_symlink() or not path.is_file():
                raise ValueError("privacy: unreviewed trial bytes")
            data = path.read_bytes()
            if hashlib.sha256(data).hexdigest() != expected:
                raise ValueError("privacy: unreviewed trial bytes")
            check(data)
            if path in (trial, source):
                check(gzip.decompress(data))
        except (OSError, EOFError, zlib.error):
            raise ValueError("privacy: cannot read trial bytes") from None
    return Result("privacy", reviewed, workflow, "passed")


def authenticate(raw, reviewer, signers, signature):
    if (not isinstance(reviewer, str) or not re.fullmatch(r"[\w.@+-]+", reviewer)
            or not signers or not signature):
        raise ValueError("missing redistribution approval")
    try:
        lines = Path(signers).read_bytes().splitlines()
        with tempfile.TemporaryDirectory() as work:
            allowed = Path(work) / "allowed"
            allowed.write_bytes(b"".join(line + b"\n" for line in lines
                                         if line.split(maxsplit=1)[:1] == [reviewer.encode()]))
            verification = subprocess.run(
                ["ssh-keygen", "-Y", "verify", "-n", "gilt-redistribution-approved-v1",
                 "-I", reviewer, "-f", allowed, "-s", signature], input=raw, capture_output=True)
    except OSError:
        raise ValueError("cannot verify redistribution approval") from None
    if verification.returncode:
        raise ValueError("invalid redistribution approval")
    redistribution_scope(raw)
    return Review(reviewer, "approved", hashlib.sha256(raw).hexdigest())


def redistribution_scope(raw):
    scope = strict_json(raw)
    if (scope["grant"] != "Cargo.toml:package.license" or scope["license"] != "GPL-3.0-only"
            or scope["unresolved"] != [] or scope["notices"] != {"LICENSE": GPL3_SHA256}
            or not scope["terms"].strip() or not scope["obligations"].strip()):
        raise ValueError("unresolved redistribution grant, terms or notices")
    return scope


def require_transfer(policy, trial, source, matching_source, reviewer, signers, signature,
                     *, reviewed, output, private_values):
    privacy = require_privacy(reviewed, policy.workflow, trial, source, output,
                              private_values=private_values)
    candidate = check_inventory(trial, source)
    if candidate != reviewed:
        raise ValueError("trial differs from reviewed candidate")
    review = authenticate(INVENTORY.read_bytes(), reviewer, signers, signature)
    result = Result("inventory", candidate, policy.workflow, "passed")
    policy.require_distribution(candidate, review, {
        "inventory": result, "matching_source": matching_source, "privacy": privacy})
    return result


def check_inventory(trial, source):
    raw = INVENTORY.read_bytes()
    scope = redistribution_scope(raw)
    root, files = sources(trial)
    manifest = strict_json(files["trial.json"])
    check_runtime(manifest["runtime"])
    candidate = Candidate(manifest["version"], manifest["revision"], manifest["host"],
                          manifest["archive_sha256"], digest(source),
                          hashlib.sha256(files["trial.json"]).hexdigest(), hashlib.sha256(raw).hexdigest())
    grant = subprocess.check_output(
        ["git", "--no-replace-objects", "show", f"{candidate.revision}:Cargo.toml"], cwd=ROOT)
    if tomllib.loads(grant.decode())["package"]["license"] != scope["license"]:
        raise ValueError("project grant differs from inventory")
    if (scope["component"] != manifest["name"] or scope["version"] != candidate.version
            or scope["host"] != candidate.target or scope["host_tools"] != manifest["toolchain"]
            or scope["bundled_dependencies"] != []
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
    measured = max(floors, key=lambda v: tuple(map(int, v.split("."))))
    expected = scope["host_runtime"]["glibc_required"]
    if measured != expected:
        raise ValueError(f"measured glibc {measured}, inventory requires {expected}")
    if scope["host_runtime"] != manifest["runtime"]:
        raise ValueError("unreviewed host runtime")
    return candidate
