import argparse
import hashlib
import json
from pathlib import Path
import shutil
import subprocess
import tempfile


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("out", type=Path)
    out = parser.parse_args().out.resolve()
    if out.exists():
        parser.error(f"{out} already exists")
    here = Path(__file__).resolve().parent
    compiler = here.parents[2] / "scripts/gilt-web"
    out.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=out.parent) as temp:
        stage = Path(temp) / "site"
        stage.mkdir()
        subprocess.run([
            compiler, "build", "query.gilt", "--baseline", "query.contracts.json",
            "--target", "web", "--view", "views.gilt", "--out", stage / "app"
        ], cwd=here, check=True)
        for source, module in (("transitions", "policy"), ("pair", "pair")):
            proof = subprocess.run([
                compiler, "build", f"{source}.vts", f"{source}.contracts.json",
                stage / f"{module}.mjs"
            ], cwd=here.parent, check=True, stdout=subprocess.PIPE)
            (stage / f"{source}.proof.json").write_bytes(proof.stdout)
        for name in ("lifecycle.mjs", "pair-controller.mjs"):
            shutil.copy(here.parent / name, stage)
        for name in ("index.html", "stations.mjs"):
            shutil.copy(here / name, stage)
        hashes = {
            file.relative_to(stage).as_posix(): hashlib.sha256(file.read_bytes()).hexdigest()
            for file in sorted(stage.rglob("*")) if file.is_file()
        }
        (stage / "manifest.json").write_text(json.dumps({"sha256": hashes}, indent=2) + "\n")
        stage.rename(out)


if __name__ == "__main__":
    main()
