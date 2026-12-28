import hashlib
from pathlib import Path
import re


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
    before = digests()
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
