import argparse
import hashlib
import json
from pathlib import Path
import re


HISTORICAL_SOURCES = {
    "transfer/source.proof": "3131b176295544b4eada36c5f3607bb9449417ef5c9ce39d3b495a71b39cc911",
    "recovery/source.proof": "505a06d858f5e4b9536f10feb4c3d086299897e3cd0ca08871944fda8dc26beb",
    "chunks/base.proof": "fc357972d71b518616efb98b2efa88bfa94b9a7704bbba6cc99979a0ef31ed44",
    "chunks/global-base.proof": "b4148575a3b6bb5d5666376b0b9609b8cfb8e77b7d6b829440eb216693cea51a",
    "chunks/global-left.proof": "f0116912f401906219351003d7ffe5af630147b1c3bb5fe070954d93497149d5",
    "chunks/global-right.proof": "6b0bb0b4906e4f1f05c294c1e705bca71ac9116f7150818890a05b2457282aef",
    "chunks/left.proof": "c141c294e88b697255d9fbaffdaf9ec85df4dde61dc79b39fa4aef6181191f90",
    "chunks/right.proof": "a47d355aa8be14aba9b41d1d997d651a63d23622db81e1a6857514557288a221",
    "chunks/merged.proof": "252c4d2d1a8c00d6e5bf9d971a171caafe3e06c0f2b1a2295edd0a4c04185cc8",
    "chunks/reversed.proof": "252c4d2d1a8c00d6e5bf9d971a171caafe3e06c0f2b1a2295edd0a4c04185cc8",
    "chunks/stale.proof": "57de7698779c1dd8a455252e74f2395513f506dd6cec9002c2941c00ccee828d",
}


def audit_history(files):
    root = Path("evidence")
    for path in files:
        if path.parent not in (root / "transfer", root / "recovery", root / "chunks"):
            continue
        recorded = path.relative_to(root).with_suffix(".proof")
        if path.suffix in (".proof", ".gilt") and str(recorded) not in HISTORICAL_SOURCES:
            raise SystemExit(f"{path}: unmapped historical source")
    sources = {}
    for name, expected in HISTORICAL_SOURCES.items():
        old = root / name
        path = old.with_suffix(".gilt")
        if old in files:
            if path in files:
                raise SystemExit(f"ambiguous historical sources: {old} and {path}")
            path = old
        if files.get(path) != expected:
            raise SystemExit(f"{path}: missing or changed source for {old}")
        sources[name] = path

    def check(record, **bindings):
        report = json.loads((root / record).read_bytes())
        for field, name in bindings.items():
            if report.get(field) != HISTORICAL_SOURCES[name]:
                raise SystemExit(f"{record}: stale {field} for {name}")
        return report

    for policy in ("transfer", "recovery"):
        check(f"{policy}/report.json", source_sha256=f"{policy}/source.proof")
    check("workflow-benchmark.json", base_sha256="transfer/source.proof")
    for prefix in ("chunks/", "chunks/global-"):
        for side in ("left", "right"):
            record = f"{prefix}{side}.chunk.json"
            candidate = f"{prefix}{side}.proof"
            chunk = check(record, base_sha256=f"{prefix}base.proof", candidate_sha256=candidate)
            source = chunk.get("candidate_source")
            if not isinstance(source, str):
                raise SystemExit(f"{record}: invalid candidate_source for {candidate}")
            embedded = source.encode("utf-8")
            if (hashlib.sha256(embedded).hexdigest() != HISTORICAL_SOURCES[candidate]
                    or embedded != sources[candidate].read_bytes()):
                raise SystemExit(f"{record}: stale candidate_source for {candidate}")


def digests():
    files = {}
    for path in Path("evidence").rglob("*"):
        if path.is_file():
            with path.open("rb") as stream:
                files[path] = hashlib.file_digest(stream, "sha256").hexdigest()
    if not files:
        raise SystemExit("No evidence files found")
    return files


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--historical", action="store_true", help="verify archived source hashes")
    args = parser.parse_args()
    before = digests()
    if args.historical:
        audit_history(before)
    documents = list(Path(".").glob("*.md"))
    for directory in ("docs", "benchmarks", "site/src/content/docs"):
        documents.extend(Path(directory).rglob("*.md"))
    reference = re.compile(r"(?<![\w/-])(?:\.\.?/)*(evidence/[\w./-]+)")
    for document in sorted(documents):
        for number, line in enumerate(document.read_text().splitlines(), 1):
            for name in reference.findall(line):
                name = name.rstrip(".")
                if not Path(name).exists():
                    print(f"{document}:{number}: stale reference: {name}")
    after = digests()
    for path in sorted(before.keys() | after.keys()):
        if before.get(path) != after.get(path):
            raise SystemExit(f"{path}: evidence changed during audit")
    print(f"Unchanged evidence files: {len(before)}")


if __name__ == "__main__":
    main()
