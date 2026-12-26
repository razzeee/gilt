import argparse
from pathlib import Path
import subprocess
import tempfile


root = Path(__file__).resolve().parent
parser = argparse.ArgumentParser()
parser.add_argument("proof", type=Path)
parser.add_argument("--check", action="store_true")
args = parser.parse_args()
with tempfile.TemporaryDirectory() as work:
    out = Path(work) / "native"
    source = Path(work) / "scanner.proof"
    source.write_text("\n".join((root / name).read_text() for name in
                                ["lexer.proof", "identifier.proof", "operator.gilt"]))
    subprocess.run([args.proof.resolve(), "native-check", source, "--out", out],
                   check=True, stdout=subprocess.DEVNULL)
    bits = (out / "actual.txt").read_text().splitlines()
    bits, lengths, operators = bits[:1024], bits[1024:66560], bits[66560:]
    if len(operators) != 65536 or set(operators) != {"0", "1"}:
        raise SystemExit("expected operator results for all byte pairs")
    pairs = [(i % 256, i // 256) for i, bit in enumerate(operators) if bit == "1"]
    if {bytes(pair) for pair in pairs} != set(b"-> == != <= >= && ||".split()):
        raise SystemExit("operator scan disagrees with grammar")
    pattern = " | ".join(f"({a}, {b})" for a, b in pairs)
    pattern = f"|pair| matches!(pair, {pattern})\n"
    dest = root / "operator_pairs.in"
    if args.check:
        if dest.read_text() != pattern:
            raise SystemExit("bootstrap operator pairs are stale")
    else:
        dest.write_text(pattern)
    if len(lengths) != 65536 or set(bits) != {"0", "1"}:
        raise SystemExit("expected four byte predicates and all byte pairs")
    starts = [int(n != "0") for n in lengths[:256]]
    continues = [int(n == "2") for n in lengths[ord("a")::256]]
    if any(n != str(starts[i % 256] * (1 + continues[i // 256])) for i, n in enumerate(lengths)):
        raise SystemExit("identifier scan cannot use independent byte classes")
    if starts + continues != list(map(int, bits[512:])):
        raise SystemExit("identifier scan disagrees with byte predicates")
    values = [int(bits[b]) + 2 * int(bits[256 + b]) + 4 * starts[b] + 8 * continues[b] for b in range(256)]
    rows = [", ".join(map(str, values[i:i + 16])) for i in range(0, 256, 16)]
    table = "[\n" + "".join(f"    {row},\n" for row in rows) + "]\n"
    dest = root / "byte_classes.in"
    if args.check:
        if dest.read_text() != table:
            raise SystemExit("bootstrap byte classes are stale")
    else:
        dest.write_text(table)
