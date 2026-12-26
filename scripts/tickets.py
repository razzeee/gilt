import argparse
from graphlib import CycleError, TopologicalSorter
import json
from pathlib import Path
import re


ROOT = Path(__file__).resolve().parents[1] / ".scratch"
STATES = {"ready-for-agent", "in-progress", "blocked", "done"}


def field(text, label):
    values = re.findall(rf"^\*\*{label}:\*\* (.+)$", text, re.MULTILINE)
    if len(values) != 1 or not values[0].strip():
        raise ValueError(f"expected one {label} field")
    return values[0].strip()


def requirements(spec, text):
    ids = set()
    for line in text.splitlines():
        declaration = line.strip().removeprefix("- ")
        if not declaration.startswith("[REQ-"):
            continue
        match = re.match(r"\[(REQ-[A-Za-z0-9_-]+)\] \S", declaration)
        if not match:
            raise ValueError(f"{spec}: invalid requirement {declaration}")
        key = match[1]
        if key in ids:
            raise ValueError(f"{spec}: duplicate requirement {key}")
        ids.add(key)
    if not ids:
        raise ValueError(f"{spec}: no requirements declared")
    return ids


def load(directory, check_coverage=False):
    spec = directory.parent / "spec.md"
    text = spec.read_text() if spec.is_file() else ""
    required = requirements(spec, text) if check_coverage or "[REQ-" in text else set()
    covered = set()
    tickets = {}
    for path in sorted(directory.glob("*.md")):
        text = path.read_text()
        header = re.match(r"# ([0-9]{2,}): (.+)\n", text)
        if not header or not path.name.startswith(header[1] + "-"):
            raise ValueError(f"{path.name}: filename and title must start with the same ticket number")
        key, title = header.groups()
        if key in tickets or key != f"{int(key):02}" or int(key) == 0:
            raise ValueError(f"{path.name}: duplicate or invalid number")
        try:
            field(text, "What to build")
            status = field(text, "Status")
            if status not in STATES:
                raise ValueError(f"unknown status {status}")
            checks = re.findall(r"^[ \t]*- \[([ xX])\][ \t]+\S", text, re.MULTILINE)
            if not checks:
                raise ValueError("missing acceptance criteria")
            if status == "done" and " " in checks:
                raise ValueError("unchecked acceptance criteria on done ticket")
            if not required and "**Requirements:**" in text:
                raise ValueError("no requirements declared in spec.md")
            if required:
                for item in field(text, "Requirements").split(","):
                    requirement = item.strip()
                    if requirement not in required:
                        raise ValueError(f"unknown requirement {requirement!r}")
                    covered.add(requirement)
            blocked = field(text, "Blocked by")
            deps = {}
            if blocked not in ("None", "None (can start immediately)"):
                for item in blocked.split("; "):
                    number, _, name = item.partition(": ")
                    if number in deps:
                        raise ValueError(f"duplicate blocker {number}")
                    deps[number] = name
            tickets[key] = (title, status, deps)
        except ValueError as error:
            raise ValueError(f"{path.name}: {error}") from error
    if not tickets:
        raise ValueError(f"no tickets in {directory}")
    if required - covered:
        raise ValueError("uncovered requirements: " + ", ".join(sorted(required - covered)))
    graph = TopologicalSorter()
    for key, (_, _, deps) in tickets.items():
        for number, name in deps.items():
            if number not in tickets or tickets[number][0] != name:
                raise ValueError(f"{key}: missing or mismatched blocker {number}: {name}")
        graph.add(key, *deps)
    try:
        graph.prepare()
    except CycleError as error:
        raise ValueError("dependency cycle: " + " -> ".join(error.args[1])) from error
    return tickets


def ready(tickets):
    for key, (title, status, deps) in tickets.items():
        if status == "ready-for-agent" and all(tickets[d][1] == "done" for d in deps):
            yield f"{key}: {title}"


def main():
    parser = argparse.ArgumentParser(description="Validate local tickets and list available work")
    parser.add_argument("feature")
    parser.add_argument("--check-coverage", action="store_true",
                        help="require every spec requirement to appear in a ticket")
    parser.add_argument("--dot", action="store_true", help="print a Graphviz dependency graph")
    args = parser.parse_args()
    try:
        tickets = load(ROOT / args.feature / "issues", check_coverage=args.check_coverage)
    except (OSError, ValueError) as error:
        parser.error(str(error))
    if args.dot:
        print("digraph tickets {")
        for key, (title, status, deps) in tickets.items():
            label = json.dumps(f"{key}: {title}\n{status}", ensure_ascii=False)
            print(f'  "{key}" [label={label}];')
            for number in deps:
                print(f'  "{number}" -> "{key}";')
        print("}")
    else:
        available = list(ready(tickets))
        print(f"{len(tickets)} valid tickets, {len(available)} ready")
        for item in available:
            print(item)


if __name__ == "__main__":
    main()
