import argparse
import json
from pathlib import Path
import re
import subprocess
import tempfile


def check(tool, path, text):
    path.write_text(text)
    run = subprocess.run([tool, "check", path, "--json"], capture_output=True, text=True)
    if run.returncode not in (0, 1):
        raise RuntimeError(run.stderr)
    return json.loads(run.stdout)


def attempts(tool, path, text, trace):
    replacements = {"&&": "||", "||": "&&", "==": "!=", "!=": "=="}
    for token in re.compile(r"&&|\|\||==|!=").finditer(text, text.index(";") + 1):
        start = token.start()
        if trace and not any(span["start"] <= start < span["end"]
                             for span in (trace["guard"], trace["selected"])):
            continue
        candidate = text[:start] + replacements[token.group()] + text[token.end():]
        yield check(tool, path, candidate)["status"] == "passed"


def measure(tool, path):
    policy = ("fn decide(a: bool, b: bool, c: bool) -> bool "
              "ensures result == if a == b { b && c } else { a || c }; "
              "{ if a == b { b && c } else { a || c } }")
    assert check(tool, path, policy)["status"] == "passed"
    for old, new in [("a == b", "a != b"), ("b && c", "b || c"), ("a || c", "a && c")]:
        contract, body = policy.split("; ")
        text = contract + "; " + body.replace(old, new)
        failure = check(tool, path, text)["diagnostics"][0]
        counts = []
        for trace in [None, failure["branch"]]:
            counts.append(next(i for i, ok in enumerate(attempts(tool, path, text, trace), 1) if ok))
        print(json.dumps({"mutation": new, "plain_checks": counts[0], "guided_checks": counts[1]}))


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("proof", type=Path)
    with tempfile.TemporaryDirectory() as work:
        measure(parser.parse_args().proof.resolve(), Path(work) / "policy.proof")
