import hashlib
import json
import os
import shlex
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
EXAMPLES = HERE.parents[1] / "examples"


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def build(driver, root):
    for name in ("checklist", "catalog", "live"):
        project = root / name
        if name == "live":
            shutil.copytree(root / "catalog", project)
            path = project / "results.json"
            data = json.loads(path.read_text())
            data["service"] = dict(url="http://127.0.0.1:18882/search",
                                   maxBytes=512, maxRows=2, timeoutMs=5000)
            path.write_text(json.dumps(data))
        else:
            subprocess.run([driver, "init", name, "--app", name], cwd=root, check=True)
            for path in (EXAMPLES / name).rglob("*"):
                if path.suffix in (".gilt", ".json"):
                    assert path.read_bytes() == (project / path.relative_to(EXAMPLES / name)).read_bytes(), path
        targets = ["native", "web"]
        if name != "checklist":
            targets.append("server")
        flags = [arg for target in targets for arg in ("--target", target)]
        env = os.environ.copy()
        if name == "live":
            cc = root / "clock-cc"
            command = shlex.join([env.get("CC", "gcc"), str(HERE / "clock.c"), "-Wl,--wrap=clock_gettime"])
            cc.write_text(f'#!/bin/sh\nexec {command} "$@"\n')
            cc.chmod(0o700)
            env["CC"] = str(cc)
        raw = subprocess.check_output([driver, "build", project, *flags, "--out",
                                       root / "build" / name, "--json"], env=env)
        (root / f"{name}.json").write_bytes(raw)
        report = json.loads(raw)
        assert report == json.loads((root / "build" / name / "build.json").read_text())
        for path, sha in report["inputs"].items():
            assert digest(project / path) == sha, path
        for path, sha in report["compiler"]["components"].items():
            assert digest(driver.parent / path) == sha, path
        assert report["compiler"]["sha256"] == digest(driver)
        assert report["source_sha256"] == digest(project / "src/main.gilt")
        assert report["source_proof"]["status"] == "passed"
        assert [item["target"] for item in report["targets"]] == targets
        if name == "live":
            proof = report["search_proof"]
            assert proof["status"] == "passed"
            assert proof["baseline_sha256"] == digest(EXAMPLES / "catalog/search.contracts.json")
        print(name, "build and source proof passed", flush=True)


def negative_controls(driver, root):
    baseline = EXAMPLES / "catalog/search.contracts.json"
    original = baseline.read_bytes()
    text = (root / "catalog/search.gilt").read_text()
    for name, old, new, message in (
        ("canceled", "active && ticket == epoch", "ticket == epoch", "counterexample: publish"),
        ("weakened", "result == (active && (ticket == epoch))", "true", "contract changed"),
    ):
        path = root / f"{name}.gilt"
        assert text.count(old) == 1
        path.write_text(text.replace(old, new))
        result = subprocess.run([driver, "prove", path, "--baseline", baseline, "--json"],
                                stdout=subprocess.PIPE)
        (root / f"{name}.json").write_bytes(result.stdout)
        report = json.loads(result.stdout)
        assert baseline.read_bytes() == original
        assert result.returncode == 1 and report["status"] == "failed", report
        issue = report["diagnostics"][0]
        assert issue["message"] == message, issue
        if name == "canceled":
            inputs = issue["counterexample"]
            assert inputs["active"] == "0" and inputs["ticket"] == inputs["epoch"]
        print(name, message, flush=True)
    subprocess.run([driver, "build", root / "catalog/search.gilt", "--baseline", baseline,
                    "--target", "web", "--emit", "module", "--out", root / "policy"], check=True)
    subprocess.run(["node", EXAMPLES / "catalog/check-search.mjs", root / "policy/program.mjs"], check=True)
    print("Search histories passed", flush=True)


def main():
    if not __debug__ or len(sys.argv) != 2:
        sys.exit("usage: python3 verify.py PATH_TO_INSTALLED_GILT")
    root = Path(tempfile.mkdtemp(prefix="gilt-apps-")).resolve()
    print(root, flush=True)
    driver = Path(sys.argv[1]).resolve(strict=True)
    (root / "build").mkdir()
    build(driver, root)
    negative_controls(driver, root)
    failures = []
    for host, command in (("web", [sys.executable, HERE / "scenario.py"]),
                          ("native", ["bash", HERE / "native"])):
        output = root / host
        output.mkdir()
        with (output / "check.log").open("w") as log:
            result = subprocess.run(command, cwd=output, stdout=log, stderr=subprocess.STDOUT)
        lines = (output / "check.log").read_text().splitlines()
        count = 20 if result.returncode else 2
        print(host, *lines[-count:], sep="\n", flush=True)
        if result.returncode:
            failures.append(host)
    if failures:
        sys.exit(f"No parity result. Failed or unavailable: {', '.join(failures)}")
    print("Both hosts passed the shared scenarios.")


if __name__ == "__main__":
    main()
