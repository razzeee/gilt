import os
import tempfile
from pathlib import Path


def check(study, directory):
    previous = study.OUT
    try:
        study.OUT = directory
        expected = {"reference", "independent", *study.FAULTS}
        for language in study.LANGUAGES:
            study.run(language)
            rows = study.load(directory / f"{language}-controls.json")
            if set(rows) != expected:
                raise RuntimeError(f"incomplete controls for {language}")
    finally:
        study.OUT = previous


if __name__ == "__main__":
    work = Path(os.environ["AUTHOR_WORK"]).resolve()
    if not (work / "run").is_file() or not (work / "model").is_dir():
        raise SystemExit("AUTHOR_WORK needs the Blood sandbox launcher and model directory")
    with tempfile.TemporaryDirectory(prefix="clearing-", dir=work) as controls:
        import clearing_author

        check(clearing_author, Path(controls))
