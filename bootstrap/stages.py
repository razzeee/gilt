import argparse
import hashlib
import json
from pathlib import Path
import resource
import subprocess
import time


ROOT = Path(__file__).resolve().parent
RUNTIME = ROOT.parent / "src/runtime.c"
RULES = ["lexer.proof", "identifier.proof", "operator.gilt", "precedence.gilt", "punctuation.gilt"]


def build(compiler, source, output):
    start = time.monotonic_ns()
    c = output.with_suffix(".c")
    with c.open("xb") as stream:
        subprocess.run([compiler, source, "c"], stdout=stream, timeout=10, check=True)
    subprocess.run(
        ["gcc", "-std=c11", "-O2", "-s", "-DGILT_FILES", "-include", RUNTIME,
         c, "-o", output],
        timeout=30, check=True,
    )
    return {
        "elapsed_ns": time.monotonic_ns() - start,
        "c_sha256": hashlib.sha256(c.read_bytes()).hexdigest(),
        "c_bytes": c.stat().st_size,
        "binary_bytes": output.stat().st_size,
    }


def bootstrap(seed, work, from_stage=False):
    work.mkdir()
    source = ROOT / "compiler.gilt"
    start = time.monotonic_ns()
    first = seed
    report = {}
    if not from_stage:
        subprocess.run(
            [seed, "runtime", source, "--out", work / "seed"],
            stdout=subprocess.DEVNULL, timeout=30, check=True,
        )
        first = work / "seed/program"
        report["seed_ns"] = time.monotonic_ns() - start
    compilers = [first]
    for name in ("stage1", "stage2"):
        compiler = work / name
        report[name] = build(compilers[-1], source, compiler)
        compilers.append(compiler)
    if (work / "stage1.c").read_bytes() != (work / "stage2.c").read_bytes():
        raise ValueError("compiler did not reproduce its own C output")
    for name in ("scan", "tables", "rules"):
        src = ROOT / f"{name}.gilt"
        report[name] = build(compilers[-1], src, work / name)
        expected = (work / f"{name}.c").read_bytes()
        for compiler in compilers[:-1]:
            if subprocess.check_output([compiler, src, "c"], timeout=10) != expected:
                raise ValueError(f"{name} translation differs between stages")
    outputs = [subprocess.check_output([c, ROOT / "scan.gilt", "scanner"], timeout=10)
               for c in compilers]
    if len(set(outputs)) != 1:
        raise ValueError("scanner translation differs between stages")
    (work / "scan.in").write_bytes(outputs[0])
    source = work / "rules.gilt"
    source.write_text("\n".join((ROOT / name).read_text() for name in RULES))
    actual = run_rules(work, source)
    if actual.count(b"\n") != 197888:
        raise ValueError("incomplete scanner rule enumeration")
    (work / "actual.txt").write_bytes(actual)
    for mode, name in [("classes", "byte_classes"), ("operators", "operator_pairs"),
                       ("precedence", "precedence")]:
        data = subprocess.check_output([work / "tables", work / "actual.txt", mode], timeout=10)
        (work / f"{name}.in").write_bytes(data)
    return compilers, report


def translate_rules(work, source):
    events = source.with_suffix(".events")
    with events.open("wb") as stream:
        subprocess.run([work / "scan", source, "0", "0"], stdout=stream, timeout=5, check=True)
    return subprocess.run([work / "rules", source, events], capture_output=True, timeout=5)


def run_rules(work, source, expected_failure=None):
    translation = translate_rules(work, source)
    translation.check_returncode()
    exe = work / f"enumerate-{source.stem}"
    subprocess.run(["gcc", "-std=c11", "-O2", "-x", "c", "-", "-o", exe],
                   input=translation.stdout, check=True, timeout=30)
    run = subprocess.run([exe], capture_output=True, timeout=5)
    if run.returncode == 2:
        start, end, x, y, result = map(int, run.stderr.split())
        inputs = [x] if y == 256 else [x, y]
        expression = source.read_bytes()[start:end].decode()
        if (expression, inputs, result) != expected_failure:
            raise ValueError(f"{source.name}:{start}: `{expression}` failed for {inputs}, result {result}")
    elif run.returncode or expected_failure is not None:
        raise ValueError(f"{source.name}: unexpected exit {run.returncode}")
    return run.stdout


def check_rules(work):
    source = work / "predicate.gilt"
    valid = "fn high(x:u8)->bool ensures result == (x >= 128); { x > 127 }"
    source.write_text(valid)
    if run_rules(work, source) != b"0\n" * 128 + b"1\n" * 128:
        raise ValueError("wrong independent byte predicate")
    source.write_text(valid.replace("127", "128"))
    if run_rules(work, source, ("result == (x >= 128)", [128], 0)) != b"0\n" * 128:
        raise ValueError("expected first contract violation at byte 128")
    source.write_text("fn equal(x:u8,y:u8)->bool ensures result == (x == y); { x <= y }")
    run_rules(work, source, ("result == (x == y)", [0, 1], 1))
    for bad in [
        valid + valid, valid.replace("127", "256"), valid.replace("127", "y"),
        valid.replace("x > 127", "x"), valid.replace("x > 127", "high(x)"),
        valid.replace("x > 127", "result"), valid.replace("x > 127", "if x { x } else { x }"),
        valid.replace("x > 127", "if x == 0 { x } else { x == 0 }"),
        valid.replace("x > 127", "x && x"), valid.replace("x > 127", "x >"),
        valid.replace("x > 127", "x == 0 @"), valid.replace(";", ""),
        valid.replace("result == (x >= 128)", "x"), valid.replace("u8", "u64"),
        valid.replace("x:u8", "x:u8,x:u8"),
    ]:
        source.write_text(bad)
        if translate_rules(work, source).returncode != 2:
            raise ValueError(f"expected rejection of {bad!r}")


def check(compilers, work):
    check_rules(work)
    source = work / "case.gilt"
    invalid = [
        "let x=x;", "let x=1; let x=2;", "let x[0];", "let x[65537];",
        "let x=18446744073709551616;", "print(unknown);", "print(1 2);",
        "let x=1; x[0]=1;", "let x[2]; x=1;", "print(1+);", "if 1 {",
        "print(length);", "print(byte(0));", 'write("open);', "let x=2",
        "if 1 { let v=1; } print(v);", "while 0 {} else {}", "slice s=b[0,1] {}",
        "lines(1) {lines(2){}}", "print(1); } program {", 'emit("a");',
    ]
    for body in invalid:
        source.write_text("program {" + body + "}")
        for compiler in compilers:
            run = subprocess.run([compiler, source, "c"], capture_output=True, timeout=5)
            if run.returncode != 2:
                raise ValueError(f"{compiler.name}: expected rejection of {body!r}")
    source.write_text("""program {
        let a[4]; let i=0;
        while i<4 { a[i]=i*3+1; i=i+1; }
        let n=arg(1);
        assert(n<4 || 1==1);
        if n<4 && a[n]>0 {print(a[n]);} else {print(0);}
        print(17-5-3); print(1+2*3); print(9/2%3);
        print(0 && 1/0); print(1 || 18446744073709551615+1);
        write("ok"); print(18446744073709551615);
        emit(0); emit(65); emit(255);
        if n==4 {print(a[n]);}
        if n==5 {print(18446744073709551615+1);}
        if n==6 {print(0-1);}
        if n==7 {print(18446744073709551615*2);}
        if n==8 {print(1/0);}
        if n==9 {print(1%0);}
        if n==10 {emit(256);}
    }""")
    for i, compiler in enumerate(compilers):
        executable = work / f"case{i}"
        build(compiler, source, executable)
        for n in range(12):
            run = subprocess.run([executable, str(n)], capture_output=True, timeout=5)
            expected = 3 * n + 1 if n < 4 else 0
            text = f"{expected}\n9\n7\n1\n0\n1\nok18446744073709551615\n"
            if run.returncode != (2 if 4 <= n <= 10 else 0) or run.stdout != text.encode() + b"\0A\xff":
                raise ValueError(f"{compiler.name}: wrong execution for n={n}: {run}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("seed", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--from-stage", action="store_true")
    args = parser.parse_args()
    compilers, report = bootstrap(args.seed.resolve(), args.output.resolve(), args.from_stage)
    check(compilers, args.output.resolve())
    for name in ("scan", "byte_classes", "operator_pairs", "precedence"):
        if (args.output / f"{name}.in").read_bytes() != (ROOT / f"{name}.in").read_bytes():
            raise SystemExit(f"bootstrap {name} is stale")
    report["child_maxrss"] = resource.getrusage(resource.RUSAGE_CHILDREN).ru_maxrss
    print(json.dumps(report, indent=2))
