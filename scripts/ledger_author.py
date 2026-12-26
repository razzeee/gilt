import hashlib
import json
import os
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
from threading import Lock

import finance_author as f


OUT = f.ROOT / "evidence/ledger-author"
MODELS = ["gpt-6.3-astra", "gpt-6.2-sol"]
LANGUAGES = ["gilt", "blood", "rust", "verus"]
FAULTS = f.FAULTS + f.EXTRA
BLOOD = Lock()


def load(path):
    return json.loads(path.read_text())


def adapter(lang):
    return "proof-lang" if lang == "gilt" else lang


def protocol():
    files = [Path(__file__), f.TEMPLATE, Path(f.__file__)]
    files.extend(Path(__file__).with_name(name + ".py") for name in
                 ("model_transport", "ledger_experiment", "search_author", "calibration_sandbox"))
    prompts = {lang: f.prompt("ledger", lang).replace("An empty batch is eligible.", f.CHANGES["ledger"])
               for lang in LANGUAGES}
    return dict(prompts=prompts, faults=FAULTS, variant="medium", attempts=2, timeout=180,
                schedule=[[model, lang, i] for i in range(2) for lang in LANGUAGES
                          for model in MODELS[::1 if i == 0 else -1]],
                hashes={p.name: hashlib.sha256(p.read_bytes()).hexdigest() for p in files})


def controls():
    for lang in LANGUAGES:
        arm = adapter(lang)
        path = OUT / f"{lang}-controls.json"
        if not path.exists():
            f.save(path, f.audit("ledger", arm, 1, f.control("ledger", arm, 1)))
        expected = dict.fromkeys(FAULTS, "reject")
        expected.update(independent="pass", reference="pass")
        if {k: v["stage"] for k, v in load(path).items()} != expected:
            raise RuntimeError(path)


def trial(row):
    model, lang, repeat = row
    arm = adapter(lang)
    d = OUT / f"{model}-{lang}-{repeat}"
    d.mkdir(exist_ok=True)
    config = load(OUT / "freeze.json")
    spec = dict(providerID="openai", id=model, variant=config["variant"])
    text = config["prompts"][lang]
    lock = BLOOD if lang == "blood" else Lock()
    for n in range(1, config["attempts"] + 1):
        prompt = d / f"prompt-{n}.json"
        response = d / f"response-{n}.json"
        grade = d / f"grade-{n}.json"
        if not prompt.exists():
            f.save(prompt, text)
            try:
                answer = f.generate("opencode", spec, text, config["timeout"], d / f"usage-{n}.json",
                                    session_root=os.environ["TMPDIR"])
            except f.TransportFailure as error:
                stage = "timeout" if error.evidence["error_type"] in ("TimeoutError", "TimeoutExpired") else "transport"
                f.save(grade, dict(stage=stage, error=str(error)))
                print(d.name, n, stage, error, flush=True)
                return
            f.save(response, answer)
        if not response.exists():
            return
        answer = load(response)
        if answer["model"] != spec or load(prompt) != text:
            raise RuntimeError(d)
        if not grade.exists():
            try:
                x = json.loads(answer["text"])
                with lock:
                    result = f.assess("ledger", arm, x)
            except (TypeError, ValueError, KeyError):
                result = dict(stage="format")
            f.save(grade, result)
        result = load(grade)
        print(d.name, n, result["stage"], flush=True)
        if result["stage"] == "pass":
            audit = d / "audit.json"
            if not audit.exists():
                with lock:
                    f.save(audit, f.audit("ledger", arm, 1, json.loads(answer["text"])))
            return
        if result["stage"] == "timeout":
            return
        text += "\nPrevious: " + answer["text"] + "\nPublic rejection: " + result.get("log", result["stage"]) + "\nRepair once."


if __name__ == "__main__":
    OUT.mkdir(exist_ok=True)
    freeze = OUT / "freeze.json"
    if not freeze.exists():
        f.save(freeze, protocol())
    if load(freeze) != protocol():
        raise RuntimeError("changed protocol")
    controls()
    with ThreadPoolExecutor(max_workers=4) as pool:
        list(pool.map(trial, protocol()["schedule"]))
