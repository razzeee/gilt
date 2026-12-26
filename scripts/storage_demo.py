#!/usr/bin/env python3
"""Exercise durable-store CLI publication, rejection and persistent retry identity."""
import argparse
import json
from pathlib import Path
import subprocess
import tempfile


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--proof", default="target/release/gilt")
    parser.add_argument("--out", type=Path, required=True)
    args = parser.parse_args()
    executable = Path(args.proof).resolve()
    args.out.mkdir(parents=True, exist_ok=False)
    observations = []
    with tempfile.TemporaryDirectory(prefix="proof-store-") as directory:
        def run(*arguments, success=True):
            result = subprocess.run([str(executable), "store", directory, *arguments], capture_output=True, text=True, timeout=10)
            assert (result.returncode == 0) == success, (arguments, result.stdout, result.stderr)
            output = json.loads(result.stdout) if success else result.stderr.strip()
            observations.append({"arguments": arguments, "exit": result.returncode, "output": output})
            return output

        assert run("init", "100", "20") == {"sender": 100, "recipient": 20}
        committed = run("transfer", "request-1", "30", "true")
        assert committed == {"accepted": True, "balances": {"sender": 70, "recipient": 50}}
        assert run("transfer", "request-1", "30", "true") == committed
        run("transfer", "request-1", "31", "true", success=False)
        assert not run("transfer", "denied", "1", "false")["accepted"]
        assert run("read") == {"sender": 70, "recipient": 50}
        for path in Path(directory).glob("*.json"):
            (args.out / path.name).write_bytes(path.read_bytes())
    summary = {"kind": "durable-store-cli-demonstration", "status": "passed", "observations": observations}
    (args.out / "summary.json").write_text(json.dumps(summary, indent=2) + "\n")
    print(json.dumps(summary, indent=2))


if __name__ == "__main__":
    main()
