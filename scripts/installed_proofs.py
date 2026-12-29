import hashlib
from itertools import product
import json

import installed_builds


SOURCE = ("fn caller(x:u8)->u8 ensures result==x; {pick(x)}\n"
          "fn pick(x:u8)->u8 ensures result==x; {x}\n"
          "fn other(x:u8)->u8 ensures result==x; {x}\n")
WEAK = SOURCE.replace("ensures result==x; {x}", "ensures true; {x}", 1)
BROKEN = SOURCE.replace("{x}", "{if x==255 {0} else {x}}", 1)
REPAIR = BROKEN.replace("{0}", "{255}")
NAMES = ("caller", "pick", "other")
CONTRACT = installed_builds.CONTRACT | {
    "functions": dict.fromkeys(NAMES, installed_builds.CONTRACT["functions"]["identity"])}
BASES = {"SOURCE": "trusted.gilt", "JSON": "trusted.json"}
FILES = {"main.gilt": SOURCE, "trusted.gilt": SOURCE, "trusted.json": json.dumps(CONTRACT)}


def report(text, source, baseline, modular):
    try:
        data = json.loads(text)
    except ValueError:
        return False
    if not isinstance(data, dict):
        return False
    changed = source == WEAK and baseline
    insufficient = source == WEAK and not baseline
    passed = source in (SOURCE, REPAIR)
    expected = {"status": "passed" if passed else "failed", "schema_version": 1,
                "semantics": "proof-pure-unsigned-v2", "tests_passed": 0,
                "proof_mode": "modular" if modular else "inline",
                "source_sha256": hashlib.sha256(source.encode()).hexdigest(),
                "baseline_sha256": hashlib.sha256(FILES[baseline].encode()).hexdigest() if baseline else None}
    if any(key not in data or data[key] != value for key, value in expected.items()):
        return False
    functions = data.get("functions")
    diagnostics = data.get("diagnostics")
    if not isinstance(functions, list) or not isinstance(diagnostics, list):
        return False
    if not all(isinstance(item, dict) for item in functions + diagnostics):
        return False
    if changed:
        return not functions and len(diagnostics) == 1 and (
            diagnostics[0].get("code") == "contract-changed" or
            (diagnostics[0].get("expression") == "true" and diagnostics[0].get("message") in
             ("contract changed", "contract or test changed")))
    if len(functions) != 3 or {f.get("name") for f in functions} != set(NAMES):
        return False
    for f in functions:
        caller = f["name"] == "caller"
        if f.get("dependencies") != (["pick"] if caller else []):
            return False
        if passed or f["name"] == "other" or (insufficient and not caller):
            if (f.get("status"), f.get("non_vacuity"), f.get("counterexample_query")) != ("verified", "sat", "unsat"):
                return False
        elif not insufficient and not (caller and modular):
            if f.get("status") != "failed" or f.get("counterexample_replayed") is not True:
                return False
    if passed:
        return not diagnostics
    if insufficient:
        return len(diagnostics) == 1 and diagnostics[0].get("code") == "contract-insufficient"
    return len(diagnostics) == (1 if modular else 2) and all(
        d.get("counterexample") in ({"x": "255"}, {"x": 255}) and d.get("code") in ("postcondition", "counterexample")
        for d in diagnostics)


def proof(Step, source, modular, baseline, stream, cached=False, shared=False):
    flags = " --modular" if modular else ""
    command = "prove main.gilt --modular --recheck edit.gilt" if cached else "prove edit.gilt" + flags
    if baseline:
        command += " --baseline " + baseline
    command += stream
    files = FILES | {"edit.gilt": source}
    passed = source in (SOURCE, REPAIR)
    code = 0 if passed else 2 if modular else 1
    if stream and not modular:
        stdout = lambda text: report(text, source, baseline, False)
        stderr = ""
    elif passed:
        hits = 5 if cached else 0
        stdout = ({"status": "passed", "proof_mode": "modular", "solver_checks": 6,
                   "cache_hits": hits, "diagnostics": []} if stream else
                  f"passed: 6 modular checks, {hits} cache hits\n" if modular else "passed: 6 solver checks\n")
        stderr = ""
    elif source == WEAK and baseline:
        message = "contract changed" if baseline.endswith("json") else "contract or test changed"
        stdout = {"status": "failed", "diagnostics": [{"source": "edit.gilt", "message": message,
                  "start": 75, "end": 79, "expression": "true"}]} if stream else ""
        stderr = "" if stream else f"gilt: edit.gilt: {message} at bytes 75..79: true\n"
    elif modular:
        weak = source == WEAK
        message = ("contract-insufficient: strengthen callee contracts for caller; callers blocked" if weak
                   else "counterexample: pick failed during replay; callers blocked")
        start, end, expr = (40, 47, "pick(x)") if weak else (75, 84, "result==x")
        diagnostic = {"source": "edit.gilt", "message": message, "start": start, "end": end,
                      "expression": expr, "function": "caller" if weak else "pick", "code": message.split(":")[0]}
        if not weak:
            diagnostic["counterexample"] = {"x": "255"}
        stdout = {"status": "failed", "diagnostics": [diagnostic]} if stream else ""
        stderr = "" if stream else f"gilt: edit.gilt: {message} at bytes {start}..{end}: {expr}\n" + (
            "" if weak else "x=255\n")
    else:
        stdout = ""
        stderr = ("((x0 255))\ngilt: edit.gilt: counterexample: pick at bytes 75..84: result==x\nx=255\n"
                  "((x0 255))\ngilt: edit.gilt: counterexample: caller at bytes 40..47: pick(x)\nx=255\n")

    def production(text):
        if stream:
            return report(text, source, baseline, modular)
        if passed:
            return all(f"{name}: verified (admitted input exists: sat; violation exists: unsat)" in text
                       for name in NAMES) and "passed; 0 tests passed; Z3" in text
        expected = ("error[contract-changed]" if baseline else "error[contract-insufficient]") if source == WEAK else (
            'counterexample: {"x":255}')
        return expected in text and "failed; 0 tests passed;" in text

    reference = (int(not passed), production, "") if shared else None
    return Step(command, files, code, stdout, stderr, reference=reference)


def cases(Step):
    for modular, stream, kind in product((False, True), ("", " --json"), ("", "SOURCE", "JSON")):
        flags = " --modular" if modular else ""
        baseline = BASES.get(kind, "")
        label = " --baseline " + kind if kind else ""
        sources = ([WEAK] if baseline or modular else []) + ([BROKEN] if not modular else []) + [SOURCE]
        if kind != "SOURCE":
            shared = f"prove FILE{flags}" + (" --baseline FILE" if kind else "") + stream
            steps = [proof(Step, s, modular, baseline, stream, shared=True) for s in sources]
            if modular and baseline:
                steps.insert(0, proof(Step, WEAK, True, "", stream, shared=True))
            yield shared, ("production", steps)
        if baseline:
            steps = [proof(Step, s, modular, baseline, stream) for s in sources]
            if modular:
                steps.insert(0, proof(Step, WEAK, True, "", stream))
            yield f"prove SOURCE{flags}{label}{stream}", ("standalone", steps)
        if modular:
            steps = [proof(Step, s, True, baseline, stream, cached)
                     for s in (WEAK, BROKEN, REPAIR) for cached in (False, True)]
            yield f"prove SOURCE --modular --recheck SOURCE{label}{stream}", ("standalone", steps)
    yield "baseline FILE --out FILE", ("production", [
        Step("baseline main.gilt --out base.json", FILES, written={"base.json": CONTRACT},
             reference=(0, lambda text: all(name + ": verified" in text for name in NAMES)
                        and "passed; 0 tests passed; Z3" in text, "")),
        Step("prove edit.gilt --baseline base.json", {"edit.gilt": WEAK}, 1,
            stderr="gilt: edit.gilt: contract changed at bytes 75..79: true\n",
            reference=(1, lambda text: "error[contract-changed]" in text, ""))])
