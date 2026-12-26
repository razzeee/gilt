import hashlib
import json
import sys
from pathlib import Path

import clearing_author as study


def replay():
    frozen = study.load(study.OUT / "freeze.json")
    row = [5, 4, 1 << 63, 0, 3, 1, 1, True, False]
    expected = [False, 5, 4, 1 << 63]
    records = []
    for model, language, repeat in frozen["schedule"]:
        directory = study.OUT / f"{model}-{language}-{repeat}"
        attempt = 2 if (directory / "grade-2.json").exists() else 1
        if study.load(directory / f"grade-{attempt}.json")["stage"] != "pass":
            raise ValueError(directory)
        response = study.load(directory / f"response-{attempt}.json")
        solution = json.loads(response["text"])
        grade = study.f.assess(
            study.TASK,
            study.adapter(language),
            solution,
            1,
            oracle_rows=[(row, expected)],
        )
        stage = grade["stage"]
        if "error[test-failed]" in grade.get("log", ""):
            stage = "reject"
        if stage not in ("pass", "reject"):
            raise RuntimeError(grade)
        records.append(
            {
                "id": directory.name,
                "attempt": attempt,
                "answer_sha256": hashlib.sha256(response["text"].encode()).hexdigest(),
                "outcome": stage,
            }
        )
    return {"input": row, "expected": expected, "replay": records}


if __name__ == "__main__":
    result = replay()
    with Path(sys.argv[1]).open("x") as out:
        json.dump(result, out, indent=2)
        out.write("\n")
