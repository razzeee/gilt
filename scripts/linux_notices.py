import argparse
import hashlib
import json
from pathlib import Path
import subprocess
import tarfile
import tomllib

from linux_manifest import GPL3_SHA256, digest

RUST_NOTICE = "COPYRIGHT-library.html"
NOTICE_PREFIXES = ("LICENSE", "COPYING", "NOTICE", "COPYRIGHT")


def output(*args):
    return subprocess.check_output(args, text=True).strip()


def project_notices():
    notices = {}
    for entry in subprocess.check_output(["git", "ls-tree", "-z", "HEAD"]).split(b"\0"):
        if not entry:
            continue
        info, name = entry.decode().split("\t", 1)
        if name.upper().startswith(NOTICE_PREFIXES):
            mode, _, oid = info.split()
            if mode not in ("100644", "100755"):
                raise SystemExit(f"{name}: expected a tracked regular notice")
            notices[name] = subprocess.check_output(["git", "cat-file", "blob", oid]).decode()
    if hashlib.sha256(notices.get("LICENSE", "").encode()).hexdigest() != GPL3_SHA256:
        raise SystemExit("LICENSE: expected the complete GNU GPL version 3 text at HEAD")
    return notices


def component(package, *, project=False):
    directory = Path(package["manifest_path"]).parent
    notices = project_notices() if project else {
        path.name: path.read_text(encoding="utf-8")
        for path in sorted(directory.iterdir())
        if path.name.upper().startswith(NOTICE_PREFIXES)
        and path.is_file()
    }
    return {key: package[key] for key in ("name", "version", "license")} | {"notices": notices}


def tree(host, edges):
    rows = output("cargo", "tree", "--locked", "--target", host, "--edges", edges,
                  "--prefix", "none", "--format", "{p}", "--color", "never")
    return {tuple(row.split()[:2]) for row in rows.splitlines()}


def inventory(files, runtime):
    host = output("rustc", "-vV").split("host: ")[1].splitlines()[0]
    metadata = json.loads(output("cargo", "metadata", "--locked", "--format-version", "1",
                                 "--filter-platform", host))
    packages = {}
    for package in metadata["packages"]:
        key = (package["name"], "v" + package["version"])
        if key in packages:
            raise SystemExit(f"Ambiguous Cargo package: {key}")
        packages[key] = package
    linked = tree(host, "normal,no-proc-macro")
    built = tree(host, "normal,build")
    if not linked <= built <= packages.keys():
        raise SystemExit("Cannot reconcile Cargo dependencies with locked metadata")
    root = metadata["resolve"]["root"]
    project = next(p for p in packages.values() if p["id"] == root)
    committed = tomllib.loads(output("git", "show", "HEAD:Cargo.toml"))["package"]
    if project["license"] != "GPL-3.0-only" or committed.get("license") != "GPL-3.0-only":
        raise SystemExit("Expected GPL-3.0-only in Cargo.toml at HEAD and in Cargo metadata")
    tools = ["bootstrap/gilt", "gilt"]
    report = {
        "project": component(project, project=True),
        "source": sorted(files - set(tools) - {"LICENSE", "licenses.txt", RUST_NOTICE}),
        "tools": tools,
        "linked": [],
        "build_only": [],
        "runtime": {"version": output("rustc", "--version"), "notice": RUST_NOTICE,
                    "sha256": hashlib.sha256(runtime).hexdigest()},
    }
    for key in sorted(built):
        if packages[key]["id"] != root:
            dependency = component(packages[key])
            if not dependency["license"] or not any(
                name.upper().startswith(("LICENSE", "COPYING")) and text.strip()
                for name, text in dependency["notices"].items()
            ):
                raise SystemExit(f"{dependency['name']}: missing dependency grant")
            report["linked" if key in linked else "build_only"].append(dependency)
    return report


def strict_json(raw):
    def unique_fields(pairs):
        fields = {}
        for key, value in pairs:
            if key in fields:
                raise ValueError(f"Duplicate JSON field: {key}")
            fields[key] = value
        return fields

    def invalid_number(value):
        raise ValueError(f"Invalid JSON number: {value}")

    return json.loads(raw, object_pairs_hook=unique_fields, parse_constant=invalid_number)


def check_review(path, archive, report):
    try:
        review = strict_json(path.read_bytes())
    except (OSError, ValueError) as error:
        raise SystemExit(f"Cannot read human review: {error}") from error
    reviewer = review.get("reviewer") if isinstance(review, dict) else None
    if not isinstance(reviewer, str) or not reviewer.strip():
        raise SystemExit("Human review requires a named reviewer")
    archive_digest = digest(archive)
    try:
        raw = Path(f"{archive}.json").read_bytes()
        manifest = strict_json(raw)
    except (OSError, ValueError) as error:
        raise SystemExit(f"Cannot read manifest: {error}") from error
    if not isinstance(manifest, dict) or manifest.get("archive_sha256") != archive_digest:
        raise SystemExit("Manifest: missing or invalid archive_sha256")
    expected = {
        "decision": "approved",
        "archive_sha256": archive_digest,
        "manifest_sha256": hashlib.sha256(raw).hexdigest(),
        "project_license": report["project"]["license"],
        "unresolved": [],
    }
    for field, value in expected.items():
        if review.get(field) != value:
            raise SystemExit(f"Human review: missing or invalid {field}")
    print(f"Redistribution review by {reviewer} covers {archive_digest}")


def encode(report):
    return (json.dumps(report, indent=2, sort_keys=True, ensure_ascii=False) + "\n").encode()


def check_archive(archive, runtime):
    prefix = archive.name.removesuffix(".tar.gz") + "/"
    files = {}
    with tarfile.open(archive, "r:gz") as tar:
        for member in tar:
            if member.isdir():
                continue
            name = member.name.removeprefix(prefix)
            if (not member.isfile() or name == member.name or name in files
                    or any(part in ("", ".", "..") for part in name.split("/"))):
                raise SystemExit(f"{member.name}: unexpected archive entry")
            files[name] = member
        report = inventory(files.keys(), runtime)
        for name, expected in [("LICENSE", report["project"]["notices"]["LICENSE"].encode()),
                               (RUST_NOTICE, runtime), ("licenses.txt", encode(report))]:
            if name not in files or tar.extractfile(files[name]).read() != expected:
                raise SystemExit(f"{name}: missing or changed notices")
    return report


def main():
    parser = argparse.ArgumentParser()
    actions = parser.add_subparsers(required=True, dest="action")
    actions.add_parser("write").add_argument("root", type=Path)
    check = actions.add_parser("check")
    check.add_argument("archive", type=Path)
    check.add_argument("review", type=Path)
    args = parser.parse_args()
    runtime = (Path(output("rustc", "--print", "sysroot")) / "share/doc/rust" / RUST_NOTICE).read_bytes()
    if not runtime.strip():
        raise SystemExit(f"{RUST_NOTICE}: empty runtime notice")
    if args.action == "check":
        report = check_archive(args.archive, runtime)
        check_review(args.review, args.archive, report)
        return
    files = {path.relative_to(args.root).as_posix() for path in args.root.rglob("*") if path.is_file()}
    report = inventory(files, runtime)
    (args.root / RUST_NOTICE).write_bytes(runtime)
    (args.root / "LICENSE").write_bytes(report["project"]["notices"]["LICENSE"].encode())
    (args.root / "licenses.txt").write_bytes(encode(report))


if __name__ == "__main__":
    main()
