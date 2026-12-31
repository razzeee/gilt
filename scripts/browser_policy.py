import hashlib
import json
import os
from pathlib import Path
import re
import subprocess


ROOT = Path(__file__).resolve().parents[1]
SCALARS = {"u8": "u8", "u64": "u64", "boolean": "bool"}
PRECEDENCE = {"||": 1, "&&": 2, "===": 3, "!==": 3, "<": 4, ">": 4, "<=": 4,
              ">=": 4, "+": 5, "-": 5, "*": 6}
EXPORT = re.compile(r"^export \{\s*(\w+) as (\w+)\s*\};$", re.M)


def digest(data):
    return hashlib.sha256(data).hexdigest()


def read_json(data):
    def unique(pairs):
        if len(dict(pairs)) != len(pairs):
            raise ValueError("duplicate key in protected baseline")
        return dict(pairs)
    value = json.loads(data, object_pairs_hook=unique)
    if not isinstance(value, dict):
        raise ValueError("expected a JSON object")
    return value


def exports(javascript, expected):
    bindings = {name: local for local, name in EXPORT.findall(javascript)}
    if bindings.keys() != set(expected):
        raise ValueError("generated JavaScript exports differ from the policy")
    return bindings


def driver(*args):
    tool = os.environ.get("GILT_DRIVER", ROOT / "stage/gilt-driver")
    result = subprocess.run([tool, *args], text=True, stdout=subprocess.PIPE)
    if result.returncode:
        print(result.stdout, end="")
        raise ValueError(f"{args[0]} rejected; no JavaScript published")
    return result.stdout.strip()


class Tokens:
    def __init__(self, source):
        self.tokens = iter(re.findall(r'//[^\n]*|"[^"\n]*"|[A-Za-z_]\w*|\d+n?|===|!==|&&|\|\||<=|>=|\S',
                                      source, re.ASCII))
        self.advance()

    def advance(self):
        self.token = next(self.tokens, "")
        while self.token.startswith("//"):
            self.token = next(self.tokens, "")

    def take(self, expected=None):
        token = self.token
        if not token or expected and token != expected:
            raise ValueError(f"expected {expected or 'token'}, found {token or 'end of input'}")
        self.advance()
        return token

    def accept(self, token):
        if self.token != token:
            return False
        self.advance()
        return True

    def name(self):
        name = self.take()
        if not re.fullmatch(r"[a-zA-Z]\w*", name) or "__" in name or name in (
                "result return export function type requires ensures true false u8 u64 boolean const let".split()):
            raise ValueError(f"invalid policy name {name}")
        return name

    def arguments(self, item):
        self.take("(")
        args = []
        if not self.accept(")"):
            while True:
                args.append(item())
                if not self.accept(","):
                    self.take(")")
                    break
        return args


class Policy(Tokens):
    def __init__(self, source):
        super().__init__(source)
        self.source = ""
        self.functions = set()
        self.emitted = set()
        self.records = {}
        self.signatures = []
        self.helpers = {}
        self.wrappers = []
        while self.accept("type"):
            name = self.name()
            self.take("=")
            self.take("{")
            fields = []
            while not self.accept("}"):
                field, kind = self.parameter()
                if field in dict(fields) or kind not in SCALARS:
                    raise ValueError("expected unique scalar fields")
                fields.append([field, kind])
                self.take(";")
            self.take(";")
            if name in self.records or not 1 <= len(fields) <= 16:
                raise ValueError("expected unique record with 1..16 fields")
            self.records[name] = dict(name=name, fields=fields)
        while self.token:
            self.function()
        if not self.functions:
            raise ValueError("expected exported policy")

    def expression(self, minimum=0):
        return self.typed(minimum)[0]

    def typed(self, minimum=0):
        if self.accept("("):
            left, kind = self.typed()
            self.take(")")
        elif self.accept("!"):
            left = f"!({self.expression(7)})"
            kind = "boolean"
        elif re.fullmatch(r"\d+n", self.token):
            left = self.take()[:-1]
            kind = None
        elif self.token in ("true", "false"):
            left = self.take()
            kind = "boolean"
        else:
            left = self.take() if self.token == "result" else self.name()
            if self.records and self.accept("."):
                left += "__" + self.name()
            if self.records and left not in self.types:
                raise ValueError(f"unknown scalar {left}")
            kind = self.types.get(left)
            if not self.records and self.token == "(":
                left += "(" + ", ".join(self.arguments(self.expression)) + ")"
            left = self.bindings.get(left, left)
        while PRECEDENCE.get(self.token, -1) >= minimum:
            op = self.take()
            right, other = self.typed(PRECEDENCE[op] + 1)
            kind = (kind or other) if op in ("+", "-", "*") else "boolean"
            left = f"({left} {op[:2]} {right})"
        if not minimum and self.accept("?"):
            yes, kind = self.typed()
            self.take(":")
            no, other = self.typed()
            kind = kind or other
            left = f"(if {left} {{ {yes} }} else {{ {no} }})"
        return left, kind

    def parameter(self):
        name = self.name()
        self.take(":")
        return [name, self.take()]

    def emit(self, name, params, returns, requires, ensures, body):
        self.emitted.add(name)
        if returns not in SCALARS or any(t not in SCALARS for _, t in params):
            raise ValueError("expected u8, u64 or boolean")
        arguments = ", ".join(f"{n}: {SCALARS[t]}" for n, t in params)
        self.source += f"fn {name}({arguments}) -> {SCALARS[returns]}\n"
        for condition in requires:
            self.source += f"requires {condition};\n"
        for condition in ensures:
            self.source += f"ensures {condition};\n"
        self.source += f"{{ {body} }}\n"

    def function(self):
        self.take("export")
        self.take("function")
        name = self.name()
        if name in self.functions:
            raise ValueError("duplicate function")
        self.functions.add(name)
        params = self.arguments(self.parameter)
        self.take(":")
        returns = self.take()
        self.take("{")
        self.bindings = {}
        flat = []
        for arg, kind in params:
            if kind in self.records:
                flat.extend([[f"{arg}__{field}", t] for field, t in self.records[kind]["fields"]])
            else:
                flat.append([arg, kind])
        self.types = dict(flat)
        if len(dict(params)) != len(params):
            raise ValueError("duplicate parameter")
        if self.records and returns not in self.records:
            raise ValueError("expected a record result")
        outputs = self.records.get(returns, {}).get("fields", [])
        result = [[f"result__{field}", kind] for field, kind in outputs]
        requires, ensures = [], []
        while self.token in ("requires", "ensures"):
            conditions = requires if self.take() == "requires" else ensures
            self.types = dict(flat + result if conditions is ensures else flat)
            self.take("(")
            conditions.append(self.expression())
            self.take(")")
            self.take(";")
        self.types = dict(flat)
        if self.records:
            self.transition(name, params, returns, flat, outputs, result, requires, ensures)
            return
        self.take("return")
        self.emit(name, params, returns, requires, ensures, self.expression())
        self.take(";")
        self.take("}")

    def transition(self, name, params, returns, flat, outputs, result, requires, ensures):
        self.signatures.append(dict(name=name, params=params, returns=returns))
        prefix = f"g_{name}__"
        args = [n for n, _ in flat]
        call = "(" + ", ".join(args) + ")"
        js_args = ", ".join(f"v_{n}" for n, _ in params)
        wrapper = [f"function w_{name}({js_args}) {{"]
        for n, t in params:
            if t in self.records:
                wrapper.append(f"  if (!v_{n} || typeof v_{n} !== 'object') throw new TypeError('expected record');")
                for field, _ in self.records[t]["fields"]:
                    wrapper.append(f"  const v_{n}__{field} = v_{n}.{field};")
        values = [f"v_{n}" for n in args]
        for value, (_, kind) in zip(values, flat):
            if kind == "u8":
                invalid = f"!Number.isInteger({value}) || {value} < 0 || {value} > 255"
            elif kind == "u64":
                invalid = f"typeof {value} !== 'bigint' || {value} < 0n || {value} > 18446744073709551615n"
            elif kind == "boolean":
                invalid = f"typeof {value} !== 'boolean'"
            else:
                raise ValueError(f"unknown parameter type {kind}")
            wrapper.append(f"  if ({invalid}) throw new TypeError('expected {kind}');")
        js_call = "(" + ", ".join(values) + ")"
        while self.accept("const"):
            key = self.name()
            if key in dict(params) or key in self.bindings or len(self.bindings) >= 16:
                raise ValueError("expected at most 16 unique local bindings")
            annotation = self.take() if self.accept(":") else None
            self.take("=")
            initializer, inferred = self.typed()
            self.take(";")
            kind = annotation or inferred or "u64"
            helper = prefix + "binding__" + key
            self.emit(helper, flat, kind, requires, [], initializer)
            self.helpers[helper] = (prefix + outputs[0][0], SCALARS[kind])
            self.types[key] = kind
            self.bindings[key] = helper + call
            wrapper.append(f"  {helper}{js_call};")
        self.take("return")
        self.take("{")
        fields = {}
        while not self.accept("}"):
            field = self.name()
            if field in fields:
                raise ValueError("duplicate result field")
            if self.accept(":"):
                fields[field] = self.expression()
            elif field in self.types:
                fields[field] = self.bindings.get(field, field)
            else:
                raise ValueError(f"unknown shorthand {field}")
            if not self.accept(","):
                self.take("}")
                break
        self.take(";")
        self.take("}")
        if fields.keys() != dict(outputs).keys():
            raise ValueError("result fields differ from declared record")
        projections = []
        for field, kind in outputs:
            projection = prefix + field
            self.emit(projection, flat, kind, requires, [], fields[field])
            projections.append(projection + call)
            wrapper.append(f"  const r_{field} = {projection}{js_call};")
        post = " && ".join(f"({condition})" for condition in ensures) or "true"
        self.emit(prefix + "post", flat + result, "boolean", requires, [f"result == ({post})"], post)
        witness = prefix + "post(" + ", ".join(args + projections) + ")"
        self.emit(prefix + "witness", flat, "boolean", requires, [witness], "true")
        actual = ", ".join(values + [f"r_{field}" for field, _ in outputs])
        record = ", ".join(f"{field}: r_{field}" for field, _ in outputs)
        wrapper.extend([f"  if (!{prefix}post({actual})) throw new Error('transition postcondition');",
                        f"  return Object.freeze({{{record}}});", "}", f"export {{ w_{name} as {name} }};"])
        self.wrappers.append("\n".join(wrapper))

    def snapshot(self, scalar):
        if not self.records:
            return scalar
        for helper in self.helpers:
            del scalar["functions"][helper]
        return dict(schema_version=1, semantics="proof-web-record-v1", records=self.records,
                    signatures=self.signatures, lowered=scalar)

    def contracts(self, reviewed):
        if not self.records:
            return reviewed
        if reviewed.keys() != {
                "schema_version", "semantics", "records", "signatures", "lowered"}:
            raise ValueError("invalid record baseline")
        scalar = reviewed["lowered"]
        if (type(reviewed["schema_version"]) is not int or reviewed["schema_version"] != 1
                or reviewed["semantics"] != "proof-web-record-v1"
                or reviewed["records"] != self.records or reviewed["signatures"] != self.signatures):
            raise ValueError("contract-changed: record layouts or signatures differ")
        for helper, (projection, kind) in self.helpers.items():
            functions = scalar["functions"]
            if helper in functions:
                raise ValueError("unexpected private helper in baseline")
            functions[helper] = dict(functions[projection], returns=kind, ensures=[])
        return scalar

    def module(self, javascript):
        exports(javascript, self.emitted)
        if not self.records:
            return javascript
        javascript = EXPORT.sub(r"const \2 = \1;", javascript)
        return javascript + "\n".join(self.wrappers) + "\n"
