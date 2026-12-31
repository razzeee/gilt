import json
import os
from pathlib import Path
import re
import subprocess
import tempfile

from browser_policy import ROOT, Tokens, digest, driver, exports, read_json


class Views(Tokens):
    def __init__(self, source, functions):
        super().__init__(source)
        self.schemas = {}
        self.strings = []
        self.code = []
        self.functions = functions
        names = set(functions)
        while self.token:
            declaration = self.take()
            name = self.identifier()
            if name in names:
                raise ValueError(f"duplicate binding {name}")
            names.add(name)
            self.take("=")
            if declaration == "json":
                schema = self.schema(0)
                self.schemas[name] = schema
                binding = f"jsonDecoder('{name}', {json.dumps(schema)})"
            elif declaration == "string":
                self.strings.append(name)
                binding = self.string()
            elif declaration == "view":
                binding = self.form() if self.token == "{" else self.policy()
            else:
                raise ValueError("expected json, string or view")
            self.take(";")
            self.code.append(f"const view_{name} = {binding};\nexport {{view_{name} as {name}}};")
        if not self.code:
            raise ValueError("expected at least one view")

    def identifier(self):
        name = self.take()
        if not re.fullmatch(r"[a-zA-Z_]\w*", name):
            raise ValueError(f"invalid binding name: {name}")
        return name

    def fields(self):
        self.take("{")
        seen = set()
        while True:
            name = self.identifier()
            if name in seen:
                raise ValueError(f"duplicate field {name}")
            seen.add(name)
            self.take(":")
            yield name
            if self.accept("}"):
                return
            self.take(",")

    def schema(self, depth):
        if depth > 4:
            raise ValueError("at most four nested lists")
        fields = []
        for name in self.fields():
            spec = dict(optional=self.accept("optional"), nullable=self.accept("nullable"))
            kind = spec["type"] = self.take()
            if kind not in ("list", "string", "bool", "u8", "u64"):
                raise ValueError(f"invalid JSON field type: {kind}")
            if kind == "list" or kind == "string" and self.token == "(":
                self.take("(")
                limit = int(self.take())
                if not 1 <= limit <= 1048576:
                    raise ValueError("expected limit in 1..1048576")
                spec["limit"] = limit
                if kind == "list":
                    self.take(",")
                    spec["fields"] = self.schema(depth + 1)
                self.take(")")
            fields.append([name, spec])
        return sorted(fields)

    def form(self):
        fields = []
        events = None
        for name in self.fields():
            kind = self.take()
            event = kind in ("input", "submit", "click", "cancel")
            if events is not None and events != event:
                raise ValueError("cannot mix events with view properties")
            events = event
            field = [name, kind]
            if event:
                action = self.take()
                if action not in ("allow", "prevent") or kind == "input" and action != "allow":
                    raise ValueError(f"invalid event action for {name}")
                field.append(action)
            elif kind == "list":
                decoder, label = self.arguments(self.identifier)
                rows = dict(self.schemas.get(decoder, [])).get(name, {})
                text = dict(rows.get("fields", [])).get(label, {})
                if text.get("type") != "string" or text["optional"] or text["nullable"]:
                    raise ValueError("list requires a declared decoder and a required string label")
                field.append(dict(decoder=decoder, label=label, limit=rows["limit"], labelLimit=text.get("limit")))
            elif kind not in ("value", "disabled", "text", "status"):
                raise ValueError(f"invalid view property for {name}")
            fields.append(field)
        return ("formEvents" if events else "formView") + f"({json.dumps(fields)})"

    def string(self):
        operations = {
            "length": ("a", "scalarCount(a)"),
            "equal": ("a,b", "a === b"),
            "concat": ("a,b", "concatStrings(stringBudget(), a, b)"),
            "slice": ("a,b,c", "scalarSlice(stringBudget(), a, b, c - b)"),
        }
        operation = self.take()
        if operation not in operations:
            raise ValueError("unknown string operation")
        params, expression = operations[operation]
        count = len(params.split(","))
        check = "!isScalarString(a)"
        if operation in ("equal", "concat"):
            check += " || !isScalarString(b)"
        elif operation == "slice":
            check += " || typeof b !== 'bigint' || typeof c !== 'bigint'"
        return (f"function({params}) {{ if (arguments.length !== {count} || {check}) "
                f"throw new TypeError('invalid string arguments'); return {expression}; }}")

    def policy(self):
        name = self.identifier()
        kind = self.functions.get(name, {}).get("returns")
        prop = self.take()
        if kind == "bool" and prop == "hidden":
            action = "node.hidden = result;"
        elif kind == "bool" and prop == "aria_pressed":
            action = "node.setAttribute('aria-pressed', String(result));"
        elif kind in ("bool", "u8") and prop in ("text", "aria_sort"):
            self.take("[")
            labels = []
            while True:
                label = json.loads(self.take())
                if not isinstance(label, str) or prop == "aria_sort" and label not in (
                        "", "ascending", "descending", "other", "none"):
                    raise ValueError("invalid view label")
                labels.append(label)
                if self.accept("]"):
                    break
                self.take(",")
            if len(labels) > 256 or kind == "bool" and len(labels) != 2:
                raise ValueError("invalid view label count")
            encoded = json.dumps(labels).replace("<", "\\u003c")
            action = (f"const value = {encoded}[Number(result)]; "
                      "if (value === undefined) throw new RangeError('missing view label'); ")
            action += ("node.textContent = value;" if prop == "text" else
                       "if (value) node.setAttribute('aria-sort', value); else node.removeAttribute('aria-sort');")
        else:
            raise ValueError("invalid view policy or property")
        return f"(node, ...args) => {{ const result = policy_{name}(...args); {action} return result; }}"

    def module(self, javascript):
        runtime = ROOT / "src/web"
        bindings = exports(javascript, self.functions)
        aliases = [f"const policy_{name} = {local};" for name, local in bindings.items()]
        libraries = [(runtime / f"{name}.js").read_text() for name in ("string", "json", "form", "events")]
        return "\n".join([javascript, *aliases, *libraries, *self.code, ""])


def baseline_views(args):
    with tempfile.TemporaryDirectory(dir=args.output.parent) as temp:
        path = Path(temp) / "contracts.json"
        driver("baseline", args.source, "--out", path)
        scalar = read_json(path.read_bytes())
        views = Views(args.view.read_text(), scalar["functions"])
        path.write_text(json.dumps(dict(contracts=scalar, json_schemas=views.schemas), indent=2) + "\n")
        os.link(path, args.output)


def build_views(args):
    if args.output.exists():
        raise ValueError(f"{args.output} already exists")
    protected = args.baseline.read_bytes()
    reviewed = read_json(protected)
    if "contracts" in reviewed and set(reviewed) != {"contracts", "json_schemas"}:
        raise ValueError("invalid web baseline")
    scalar = reviewed.get("contracts", reviewed)
    source = args.view.read_bytes()
    views = Views(source.decode(), scalar["functions"])
    if "contracts" in reviewed and json.dumps(views.schemas, sort_keys=True) != json.dumps(
            reviewed["json_schemas"], sort_keys=True):
        raise ValueError("contract-changed: JSON schema differs")
    with tempfile.TemporaryDirectory(dir=args.output.parent) as temp:
        contracts = Path(temp) / "contracts.json"
        contracts.write_text(json.dumps(scalar))
        out = Path(temp) / "app"
        driver("build", args.source, "--baseline", contracts, "--target", "web", "--out", out)
        module = out / "program.mjs"
        module.write_text(views.module(module.read_text()))
        subprocess.run(["node", module], check=True)
        report = out / "build.json"
        data = read_json(report.read_bytes())
        data["artifacts"][0]["sha256"] = digest(module.read_bytes())
        data.update(baseline_sha256=digest(protected), view_sha256=digest(source))
        if views.strings:
            data["runtime_only_strings"] = views.strings
        if views.schemas:
            data["runtime_only_json"] = list(views.schemas)
        report.write_text(json.dumps(data, indent=2) + "\n")
        out.rename(args.output)
