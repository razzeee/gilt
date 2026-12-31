import hashlib
from itertools import product
import json

import installed_builds


MISSING_Z3 = "missing Z3 executable; set GILT_Z3 or install z3"
SOURCE = ("fn caller(x:u8)->u8 ensures result==x; {pick(x)}\n"
          "fn pick(x:u8)->u8 ensures result==x; {x}\n"
          "fn other(x:u8)->u8 ensures result==x; {x}\n")
WEAK = SOURCE.replace("ensures result==x; {x}", "ensures true; {x}", 1)
BROKEN = SOURCE.replace("{x}", "{if x==255 {0} else {x}}", 1)
REPAIR = BROKEN.replace("{0}", "{255}")
BLOCKED = {"code": "dependency-unverified", "start": 40, "end": 47,
           "message": "`caller` depends on a function whose proof did not pass"}
NAMES = ("caller", "pick", "other")
CONTRACT = installed_builds.CONTRACT | {
    "functions": dict.fromkeys(NAMES, installed_builds.CONTRACT["functions"]["identity"])}
BASES = {"SOURCE": "trusted.gilt", "JSON": "trusted.json"}
FILES = {"main.gilt": SOURCE, "trusted.gilt": SOURCE, "trusted.json": json.dumps(CONTRACT)}


def changed_contract(name, start, end):
    return {"code": "contract-changed", "start": start, "end": end,
            "message": f"protected signature or contract for `{name}` changed or disappeared; "
                       "implementation changes cannot authorize specification changes"}


def report(text, source, baseline, modular, production=False):
    try:
        data = json.loads(text)
    except (ValueError, TypeError):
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
    if any(key not in data or type(data[key]) is not type(value) or data[key] != value for key, value in expected.items()):
        return False
    functions = data.get("functions")
    diagnostics = data.get("diagnostics")
    if not isinstance(functions, list) or not isinstance(diagnostics, list):
        return False
    if not all(isinstance(item, dict) for item in functions + diagnostics):
        return False
    if changed:
        message = "contract changed" if baseline.endswith("json") else "contract or test changed"
        diagnostic = changed_contract("pick", 75, 79) if production else {
            "source": "edit.gilt", "start": 75, "end": 79, "message": message, "expression": "true"}
        return not functions and diagnostics == [diagnostic]
    if len(functions) != 3 or not all(isinstance(f.get("name"), str) for f in functions):
        return False
    if {f["name"] for f in functions} != set(NAMES):
        return False
    for f in functions:
        caller = f["name"] == "caller"
        if f.get("dependencies") != (["pick"] if caller else []):
            return False
        state = ("verified", "sat", "unsat")
        if insufficient and caller:
            state = ("inconclusive", "sat", "sat")
        elif source == BROKEN and f["name"] != "other":
            state = ("blocked", "not-run", "not-run") if caller and modular else ("failed", "sat", "sat")
        if ((f.get("status"), f.get("non_vacuity"), f.get("counterexample_query")) != state
                or f.get("counterexample_replayed") is not (state[0] == "failed")):
            return False
    if passed:
        return not diagnostics
    if insufficient:
        return diagnostics == [{"code": "contract-insufficient", "start": 40, "end": 47,
            "message": "`caller` is correct under concrete expansion, but cannot be proved using only its "
                       "callees' published guarantees; strengthen those contracts explicitly"}]
    if production:
        failure = {"code": "postcondition", "message": "postcondition of `pick` does not hold",
                   "start": 75, "end": 84, "counterexample": {"x": 255},
                   "branch": {"guard": {"start": 90, "end": 96}, "condition": True,
                              "selected": {"start": 98, "end": 99}, "result": 0}}
        return diagnostics == [failure, BLOCKED if modular else failure]
    return diagnostics == [{"source": "edit.gilt", "message": "counterexample: "+name,
                            "start": start, "end": end, "expression": expr, "function": name,
                            "code": "counterexample", "counterexample": {"x": "255"}}
                           for name, start, end, expr in (("pick", 75, 84, "result==x"), ("caller", 40, 47, "pick(x)"))]


def proof(Step, source, modular, baseline, stream, cached=False, shared=False):
    flags = " --modular" if modular else ""
    command = "prove main.gilt --modular --recheck edit.gilt" if cached else "prove edit.gilt" + flags
    if baseline:
        command += " --baseline " + baseline
    command += stream
    files = FILES | {"edit.gilt": source}
    passed = source in (SOURCE, REPAIR)
    code = int(not passed)
    if stream and not modular:
        stdout = lambda text: report(text, source, baseline, False)
        stderr = ""
    elif passed:
        if stream:
            stdout = {"status": "passed", "proof_mode": "modular", "solver_checks": 6,
                      "cache_hits": 5 if cached else 0, "diagnostics": []}
        elif modular:
            stdout = "passed: 6 modular checks, 0 cache hits\n"
            if cached:
                stdout += "passed: 6 modular checks, 5 cache hits\n"
        else:
            stdout = "passed: 6 solver checks\n"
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
        functions = [{"name": "pick", "status": "verified" if weak else "failed"},
                     {"name": "caller", "status": "inconclusive" if weak else "blocked"},
                     {"name": "other", "status": "verified"}]
        diagnostics = [diagnostic]
        if not weak:
            diagnostic["counterexample"] = {"x": "255"}
            functions[1].update(non_vacuity="not-run", counterexample_query="not-run", counterexample_replayed=False)
            diagnostics.append(BLOCKED | {"source": "edit.gilt", "expression": "pick(x)", "function": "caller"})
        stdout = {"status": "failed", "proof_mode": "modular", "functions": functions,
                  "diagnostics": diagnostics} if stream else ""
        stderr = ""
        if not stream:
            stderr = "".join(f"{f['name']}: {f['status']}\n" for f in functions)
            stderr += f"gilt: edit.gilt: {message} at bytes {start}..{end}: {expr}\n"
            if not weak:
                stderr += ("x=255\ngilt: edit.gilt: error[dependency-unverified]: "
                           f"{BLOCKED['message']} at bytes 40..47: pick(x)\n")
    else:
        stdout = ""
        stderr = ("((x0 255))\ngilt: edit.gilt: counterexample: pick at bytes 75..84: result==x\nx=255\n"
                  "((x0 255))\ngilt: edit.gilt: counterexample: caller at bytes 40..47: pick(x)\nx=255\n")

    def production(text):
        if stream:
            return report(text, source, baseline, modular, production=True)
        if passed:
            return all(f"{name}: verified (admitted input exists: sat; violation exists: unsat)" in text
                       for name in NAMES) and "passed; 0 tests passed; Z3" in text
        if modular and source == BROKEN:
            return (text.count("error[") == 2 and text.count("counterexample:") == 1
                    and "error[postcondition]: postcondition of `pick` does not hold" in text
                    and 'counterexample: {"x":255}' in text and "edit.gilt:2:27" in text
                    and f"error[dependency-unverified]: {BLOCKED['message']}" in text
                    and "edit.gilt:1:41" in text and "failed; 0 tests passed;" in text)
        expected = ("error[contract-changed]" if baseline else "error[contract-insufficient]") if source == WEAK else (
            'counterexample: {"x":255}')
        return expected in text and "failed; 0 tests passed;" in text

    reference = (code, production, "") if shared else None
    return Step(command, files, code, stdout, stderr, reference=reference)


def cases(Step):
    for modular, stream, kind in product((False, True), ("", " --json"), ("", "SOURCE", "JSON")):
        flags = " --modular" if modular else ""
        baseline = BASES.get(kind, "")
        label = " --baseline " + kind if kind else ""
        sources = ([WEAK] if baseline or modular else []) + ([BROKEN] if baseline or not modular else []) + [SOURCE]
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
        Step("baseline bad.gilt --out base.json",
             {"bad.gilt": "fn keep(x:u8)->u8 ensures result==x; {if x==255 {0} else {x}}"}, 1,
             stderr="((x0 255))\ngilt: bad.gilt: counterexample: keep at bytes 26..35: result==x\nx=255\n",
             unchanged=True, reference=(1, lambda text: "error[postcondition]" in text
                                        and 'counterexample: {"x":255}' in text, "")),
        Step("baseline bad.gilt --out base.json",
             {"bad.gilt": "fn keep(x:u8)->u8 {x} test wrong { keep(1)==0 }"}, 1,
             stderr="gilt: bad.gilt: failed test: wrong at bytes 35..45: keep(1)==0\n",
             unchanged=True, reference=(1, lambda text: "error[test-failed]: test `wrong` failed" in text, "")),
        Step("baseline main.gilt --out base.json", FILES, 2, env={"GILT_Z3": "./missing-z3"},
             stderr=f"gilt: incomplete [missing-dependency]: {MISSING_Z3}\n", unchanged=True,
             reference=(1, lambda text: "error[solver]: cannot start Z3 `./missing-z3`" in text, "")),
        Step("baseline main.gilt --out base.json", FILES, written={"base.json": CONTRACT},
             reference=(0, lambda text: all(name + ": verified" in text for name in NAMES)
                        and "passed; 0 tests passed; Z3" in text, "")),
        Step("prove edit.gilt --baseline base.json", {"edit.gilt": WEAK}, 1,
            stderr="gilt: edit.gilt: contract changed at bytes 75..79: true\n",
            reference=(1, lambda text: "error[contract-changed]" in text, ""))])
