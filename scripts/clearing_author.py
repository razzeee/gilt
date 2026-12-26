import hashlib
import json
import os
import random
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

import finance_author as f
from ledger_author import LANGUAGES, MODELS, adapter, load

TASK = "clearing"
OUT = f.ROOT / "evidence/clearing-author"
MAX = f.MAX
HALF = 1 << 63
f.ARGS[TASK] = "left right last seq send back fee authorized frozen"
f.NAMES[TASK] = "accepted available credited recorded"
f.RULES[
    TASK
] = """Maintain a two-bank settlement service. The old implementation is below.
State: left and right balances, last sequence. Outputs available, credited, recorded replace them.
Replace the old policy. Require authorized and a nonzero send or back. Sequence numbers now roll
over: accept only forward distances strictly between zero and half a cycle on the 2^64 ring.
Set last to seq on success. A frozen account permits only a strict increase of left after fees.
Settle simultaneously: send goes left to right, back goes right to left, fee leaves the system
from left. Require both mathematical final balances to fit u64. No gross funding check, no limit
on the sum of balances. Reject exactly when a requirement fails. All input combinations are valid.
Old body: ["authorized && !frozen && seq > last && send > 0 && send <= left && send <= MAX - right",
"if accepted { left - send } else { left }","if accepted { right + send } else { right }",
"if accepted { seq } else { last }"]. Old checks only protected recorded.
Each expression must fit 2000 characters. For constants use only 0, 1 and MAX."""

FRESH = "if seq > last { seq - last <= MAX - (seq - last) } else { last - seq > MAX - (last - seq) && last - seq - 1 > MAX - (last - seq) }"
OUTWARD = "!frozen && send - back <= left && fee <= left - (send - back) && send - back <= MAX - right"
INWARD = "back - send <= right && (if back - send > fee { back - send - fee <= MAX - left } else { !frozen && fee - (back - send) <= left })"
BODY = [
    f"authorized && (send > 0 || back > 0) && ({FRESH}) && (if send >= back {{ {OUTWARD} }} else {{ {INWARD} }})",
    "if accepted { if send >= back { left - (send - back) - fee } else { if back - send > fee { left + (back - send - fee) } else { left - (fee - (back - send)) } } } else { left }",
    "if accepted { if send >= back { right + (send - back) } else { right - (back - send) } } else { right }",
    "if accepted { seq } else { last }",
]
FAULTS = {
    "no-wrap": (0, FRESH, "seq > last && seq - last <= MAX - (seq - last)"),
    "long-forward": (0, "seq - last <= MAX - (seq - last)", "true"),
    "antipode": (
        0,
        "last - seq > MAX - (last - seq) && last - seq - 1 > MAX - (last - seq)",
        "last - seq > MAX - (last - seq)",
    ),
    "gross-funds": (0, "authorized", "authorized && send <= left"),
    "gross-capacity": (0, "authorized", "authorized && back <= MAX - left"),
    "fee-first": (0, "authorized", "authorized && fee <= left"),
    "net-zero": (0, "(send > 0 || back > 0)", "send != back"),
    "zero-gross": (0, "(send > 0 || back > 0)", "true"),
    "frozen-flat": (0, "!frozen && fee -", "(!frozen || fee == back - send) && fee -"),
    "exact-fee": (0, "fee <= left", "fee < left"),
    "exact-credit": (0, "send - back <= MAX", "send - back < MAX"),
    "exact-debit": (0, "back - send <= right", "back - send < right"),
    "lost-fee": (1, "left - (send - back) - fee", "left - (send - back)"),
    "lost-credit": (2, "right + (send - back)", "right"),
    "consume-rejection": (3, "else { last }", "else { seq }"),
}


def oracle(row):
    a, b, last, seq, x, y, fee, auth, frozen = row
    u, v = a + y - x - fee, b + x - y
    if (
        auth
        and (x or y)
        and 0 < (seq - last) % (MAX + 1) < HALF
        and 0 <= u <= MAX
        and 0 <= v <= MAX
        and (not frozen or u > a)
    ):
        return [True, u, v, seq]
    return [False, a, b, last]


def cases():
    base = [5, 4, 0, 1, 3, 1, 1, True, False]
    edits = [
        {},
        {2: MAX, 3: 0},
        {3: MAX},
        {2: HALF, 3: 0},
        {4: 6, 5: 4},
        {0: MAX},
        {0: 0, 4: 0, 5: 4, 6: 2, 8: True},
        {4: 1},
        {4: 0, 5: 0},
        {4: 1, 5: 2, 8: True},
        {6: 3},
        {1: MAX - 2},
        {4: 0, 5: 4},
        {7: False},
        {3: 0},
        {4: MAX, 5: MAX},
    ]
    return [[edit.get(i, v) for i, v in enumerate(base)] for edit in edits]


def corpus():
    for row in cases():
        yield row, oracle(row)
    rng = random.Random(384)
    for _ in range(60):
        state = [
            rng.choice([0, 5, MAX]),
            rng.choice([0, 5, MAX]),
            rng.choice([0, MAX, HALF]),
        ]
        for _ in range(12):
            seq = (state[2] + rng.choice([0, 1, 2, HALF - 1, HALF, HALF + 1, MAX])) % (
                MAX + 1
            )
            row = [
                *state,
                seq,
                *rng.choices([0, 1, 2, MAX - 1, MAX], k=3),
                rng.randrange(4) != 0,
                bool(rng.randrange(2)),
            ]
            expected = oracle(row)
            yield row, expected
            state = expected[1:]


def audit(arm, x):
    result = {
        "independent": f.assess(TASK, arm, x, 1, oracle_rows=corpus()),
        "reference": f.assess(TASK, arm, dict(x, body=BODY)),
    }
    if "error[test-failed]" in result["independent"].get("log", ""):
        result["independent"]["stage"] = "reject"
    for fault, (i, old, new) in FAULTS.items():
        body = BODY.copy()
        body[i] = body[i].replace(old, new, 1)
        if body == BODY:
            raise ValueError(fault)
        result[fault] = f.assess(TASK, arm, dict(x, body=body))
    return result


def trial(row):
    model, lang, n = row
    arm = adapter(lang)
    d = OUT / f"{model}-{lang}-{n}"
    d.mkdir(exist_ok=True)
    text = config["prompts"][lang]
    for i in (1, 2):
        prompt, response, grade = [
            d / f"{k}-{i}.json" for k in ("prompt", "response", "grade")
        ]
        if not prompt.exists():
            f.save(prompt, text)
            try:
                answer = f.generate(
                    "opencode",
                    {"providerID": "openai", "id": model, "variant": "medium"},
                    text,
                    180,
                    d / f"usage-{i}.json",
                    session_root=os.environ["TMPDIR"],
                )
            except f.TransportFailure as e:
                stage = (
                    "timeout"
                    if e.evidence["error_type"] in ("TimeoutError", "TimeoutExpired")
                    else "transport"
                )
                f.save(grade, {"stage": stage, "error": str(e)})
                return
            f.save(response, answer)
        if not response.exists():
            return
        answer = load(response)
        if load(prompt) != text or answer["model"]["id"] != model:
            raise ValueError(d)
        if not grade.exists():
            try:
                x = json.loads(answer["text"])
                result = f.assess(TASK, arm, x)
            except (TypeError, KeyError, ValueError):
                result = {"stage": "format"}
            f.save(grade, result)
        result = load(grade)
        print(d.name, i, result["stage"], flush=True)
        if result["stage"] == "pass":
            if not (d / "audit.json").exists():
                f.save(d / "audit.json", audit(arm, json.loads(answer["text"])))
            return
        if result["stage"] == "timeout":
            return
        text += (
            "\nPrevious: "
            + answer["text"]
            + "\nPublic rejection: "
            + result.get("log", result["stage"])
            + "\nRepair once."
        )


def run(lang):
    path = OUT / f"{lang}-controls.json"
    if not path.exists():
        checks = [f"{k} == ({e})" for k, e in zip(f.NAMES[TASK].split(), BODY)]
        f.save(
            path,
            audit(adapter(lang), {"body": BODY, "checks": checks, "cases": cases()}),
        )
    for k, g in load(path).items():
        if g["stage"] != ("reject" if k in FAULTS else "pass"):
            raise RuntimeError((lang, k, g))
    print(lang, "controls passed", flush=True)


if __name__ == "__main__":
    OUT.mkdir(exist_ok=True)
    files = [
        Path(__file__),
        Path(f.__file__),
        f.TEMPLATE,
        Path(__file__).with_name("model_transport.py"),
    ]
    config = {
        "variant": "medium",
        "attempts": 2,
        "timeout": 180,
        "prompts": {
            l: f.prompt(TASK, l).replace(
                "debit and credit mean new sender and recipient balances.", ""
            )
            for l in LANGUAGES
        },
        "schedule": [
            [m, l, n]
            for n in range(2)
            for l in LANGUAGES
            for m in MODELS[:: 1 if n == 0 else -1]
        ],
        "faults": list(FAULTS),
        "hashes": {p.name: hashlib.sha256(p.read_bytes()).hexdigest() for p in files},
    }
    freeze = OUT / "freeze.json"
    if freeze.exists() and load(freeze) != config:
        raise RuntimeError("changed protocol")
    with ThreadPoolExecutor(max_workers=4) as pool:
        list(pool.map(run, LANGUAGES))
        if not freeze.exists():
            f.save(freeze, config)

        def trials(lang):
            for row in config["schedule"]:
                if row[1] == lang:
                    trial(row)

        list(pool.map(trials, LANGUAGES))
