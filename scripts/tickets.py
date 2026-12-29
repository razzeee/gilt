import argparse
from dataclasses import dataclass
from graphlib import CycleError, TopologicalSorter
import json
from pathlib import Path
import re


ROOT = Path(__file__).resolve().parents[1] / ".scratch"
STATES = {"ready-for-agent", "in-progress", "blocked", "done"}


@dataclass
class Ticket:
    title: str
    status: str
    deps: dict[str, str]
    reason: str | None

    def unfinished(self, tickets):
        return sorted((d for d in self.deps if tickets[d].status != "done"), key=int)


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
            reasons = re.findall(r"^\*\*Reason:\*\*(.*)$", text, re.MULTILINE)
            reason = None
            if reasons:
                if len(reasons) != 1 or not reasons[0].strip():
                    raise ValueError("expected one nonempty Reason field")
                if status not in ("blocked", "in-progress"):
                    raise ValueError("Reason requires blocked or in-progress status")
                reason = reasons[0].strip()
            tickets[key] = Ticket(title, status, deps, reason)
        except ValueError as error:
            raise ValueError(f"{path.name}: {error}") from error
    if not tickets:
        raise ValueError(f"no tickets in {directory}")
    if required - covered:
        raise ValueError("uncovered requirements: " + ", ".join(sorted(required - covered)))
    graph = TopologicalSorter()
    for key, ticket in tickets.items():
        for number, name in ticket.deps.items():
            if number not in tickets or tickets[number].title != name:
                raise ValueError(f"{key}: missing or mismatched blocker {number}: {name}")
        graph.add(key, *ticket.deps)
    try:
        graph.prepare()
    except CycleError as error:
        raise ValueError("dependency cycle: " + " -> ".join(error.args[1])) from error
    return tickets


def ready(tickets):
    for key, ticket in tickets.items():
        if ticket.status == "ready-for-agent" and not ticket.unfinished(tickets):
            yield f"{key}: {ticket.title}"


def print_status(tickets):
    counts = dict.fromkeys(("done", "in-progress", "blocked", "ready", "waiting"), 0)
    lines = []
    for key in sorted(tickets, key=int):
        ticket = tickets[key]
        state = ticket.status
        unfinished = ticket.unfinished(tickets)
        if state == "ready-for-agent":
            state = "waiting" if unfinished else "ready"
        counts[state] += 1
        if state != "done":
            line = f"{key}: {ticket.title} [{state}]"
            if unfinished:
                line += f" (blocked by: {', '.join(unfinished)})"
            lines.append(line)
            if ticket.reason:
                lines.append(f"  Reason: {ticket.reason}")
    print(", ".join(f"{n} {state.replace('-', ' ')}" for state, n in counts.items()))
    for line in lines:
        print(line)


def main():
    parser = argparse.ArgumentParser(description="Validate local tickets and list available work")
    parser.add_argument("feature")
    parser.add_argument("--check-coverage", action="store_true",
                        help="require every spec requirement to appear in a ticket")
    output = parser.add_mutually_exclusive_group()
    output.add_argument("--dot", action="store_true", help="print a Graphviz dependency graph")
    output.add_argument("--status", action="store_true", help="show unfinished work and blockers")
    args = parser.parse_args()
    try:
        tickets = load(ROOT / args.feature / "issues", check_coverage=args.check_coverage)
    except (OSError, ValueError) as error:
        parser.error(str(error))
    if args.status:
        print_status(tickets)
    elif args.dot:
        print("digraph tickets {")
        for key, ticket in tickets.items():
            label = json.dumps(f"{key}: {ticket.title}\n{ticket.status}", ensure_ascii=False)
            print(f'  "{key}" [label={label}];')
            for number in ticket.deps:
                print(f'  "{number}" -> "{key}";')
        print("}")
    else:
        available = list(ready(tickets))
        print(f"{len(tickets)} valid tickets, {len(available)} ready")
        for item in available:
            print(item)


if __name__ == "__main__":
    main()
