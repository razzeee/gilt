import hashlib
import itertools
import json
import os
import platform
import select
from pathlib import Path
import shutil
import signal
import struct
import subprocess
import sys
import tempfile
import unittest
from dataclasses import replace
from unittest.mock import patch

from scripts.browser_cases import BrowserCases
from scripts.package_release_cases import PackageRelease


ROOT = Path(__file__).resolve().parents[1]
MAX = 2**64 - 1
MISSING = [tool for tool in ("clang", "wasm-ld") if not shutil.which(tool)]
NATIVE_WEB = ("--target", "native", "--target", "web")
TARGETS = NATIVE_WEB if MISSING else ("--target", "all")
MAC_TOOLS = ("clang", "ld64.lld", "llvm-nm", "llvm-objdump")


def run(*args, **kwargs):
    check = kwargs.pop("check", False)
    result = subprocess.run(args, text=True, capture_output=True, timeout=kwargs.pop("timeout", 60), **kwargs)
    if check and result.returncode:
        raise AssertionError(f"{args}: {result.stdout}\n{result.stderr}")
    return result


def write_exit_tool(path, status):
    path.write_text(f"#!/bin/sh\nexit {status}\n")
    path.chmod(0o700)


def check_stage(stage):
    if os.path.lexists(stage / "gilt"):
        raise AssertionError(f"unexpected installed shell: {stage / 'gilt'}")


class SelfHost(BrowserCases, PackageRelease, unittest.TestCase):
    def linux_arm64_image(self, source, kind, path, elf_type):
        self.trusted.write_text(source)
        self.source.write_text(source)
        result = run(self.tool, "build", self.source, "--baseline", self.trusted,
                     "--target", "linux-arm64", "--emit", kind, "--out", self.out, "--json", check=True)
        report = json.loads(result.stdout)
        self.assertEqual(report, json.loads((self.out / "build.json").read_bytes()))
        self.assertEqual(report["source_proof"]["status"], "passed")
        artifacts = report["artifacts"]
        self.assertEqual([a["path"] for a in artifacts], [path] if kind == "exe" else [path, "program.h"])
        for artifact in artifacts:
            self.assertEqual((artifact["target"], artifact["backend"]), ("linux-arm64", "direct"))
            self.assertEqual(artifact["abi"], "aarch64-linux" if kind == "exe" else "aarch64-linux-aapcs64-gilt-v1")
            self.assertEqual(artifact["execution"], "not-run")
            self.assertEqual(artifact["translation_validation"], "not-run")
            self.assertEqual(artifact["sha256"], hashlib.sha256((self.out / artifact["path"]).read_bytes()).hexdigest())
        if kind == "exe":
            self.assertEqual(artifacts[0]["startup"], "not-run")
        image = (self.out / path).read_bytes()
        self.assertEqual(image[:7], b"\x7fELF\x02\x01\x01")
        self.assertEqual(image[16:20], bytes([elf_type, 0, 183, 0]))
        return image

    def test_linux_arm64_executable(self):
        image = self.linux_arm64_image("fn flip(x:u8)->u8 {255-x}", "exe", "program", 2)
        self.assertTrue(os.access(self.out / "program", os.X_OK))
        self.assertEqual(int.from_bytes(image[24:32], "little"), 0x400078)
        self.assertEqual(int.from_bytes(image[96:104], "little"), len(image))
        for instruction in (0xd28007e8, 0xd2800808, 0xd2800ba8, 0xd4000001, 0xcb030163):
            self.assertIn(instruction.to_bytes(4, "little"), image[120:])

    def linux_arm64_mappings(self, path, expected):
        symbols = run("readelf", "-Ws", path, check=True).stdout
        rows = [line.split() for line in symbols.splitlines() if "$" in line]
        self.assertEqual([(int(row[1], 16), row[7]) for row in rows], expected)
        for row in rows:
            self.assertEqual(row[2:7], ["0", "NOTYPE", "LOCAL", "DEFAULT", "1"])
        sections = run("readelf", "-WS", path, check=True).stdout.splitlines()
        symtab, = [line.split() for line in sections if ".symtab " in line]
        self.assertEqual(int(symtab[-2]), len(expected) + 1)

    def test_linux_arm64_object(self):
        image = self.linux_arm64_image("fn even(x:u8)->u8 requires x%2==0; {x}", "object", "program.o", 1)
        symbols = run("readelf", "-Ws", self.out / "program.o", check=True).stdout
        self.assertRegex(symbols, r"40 FUNC\s+GLOBAL DEFAULT\s+1 gilt_v1_even")
        self.linux_arm64_mappings(self.out / "program.o", [(0, "$x"), (40, "$d")])
        self.assertIn("int32_t gilt_v1_even(uint8_t input, uint8_t *output);", (self.out / "program.h").read_text())
        self.assertIn(bytes.fromhex("610000b520008052c0035fd6021c0012c300001060686238"
                                    "600000351f2003d522000039c0035fd6") + bytes([0, 2])*128, image)

    def test_linux_arm64_code_only_object(self):
        self.linux_arm64_image("fn echo(x:u64)->u64 {x}", "object", "program.o", 1)
        self.linux_arm64_mappings(self.out / "program.o", [(0, "$x")])
        symbols = run("readelf", "-Ws", self.out / "program.o", check=True).stdout
        self.assertRegex(symbols, r"0000000000000000\s+24 FUNC\s+GLOBAL DEFAULT\s+1 gilt_v1_echo")

    @unittest.skipUnless(shutil.which("clang"), "requires Clang")
    def test_linux_arm64_instructions(self):
        image = self.linux_arm64_image("fn adjust(x:u8)->u8 {(255-x)/2*2+x%2}", "exe", "program", 2)
        obj = self.work / "expected.o"
        run("clang", "--target=aarch64-linux", "-c", ROOT / "tests/linux_arm64.s", "-o", obj, check=True)
        sections = run("readelf", "-WS", obj, check=True).stdout.splitlines()
        text, = [line.split(".text ")[1].split() for line in sections if ".text " in line]
        start, size = int(text[2], 16), int(text[3], 16)
        self.assertEqual(image[120:], obj.read_bytes()[start:start+size])

    def test_linux_arm64_project(self):
        run(self.tool, "init", cwd=self.work, check=True)
        name = "src/main.gilt"
        (self.work / name).write_bytes((ROOT / "tests/invert-reviewed.gilt").read_bytes())
        run(self.tool, "baseline", name, "--out", "review.json", cwd=self.work, check=True)
        baseline = json.loads((self.work / "review.json").read_text())
        (self.work / "contracts.json").write_text(json.dumps({name: baseline}))
        result = run(self.tool, "--cli-version", "2", "build", ".", "--target", "linux-arm64",
                     "--out", self.out, "--jsonl", cwd=self.work, check=True)
        events = [json.loads(line) for line in result.stdout.splitlines()]
        artifact, = [e["result"] for e in events if e.get("result", {}).get("phase") == "artifact"]
        self.assertEqual(artifact["target"], "linux-arm64")
        self.assertEqual((self.out / name / "program").read_bytes()[16:20], b"\x02\x00\xb7\x00")

    def test_linux_arm64_sharedlib(self):
        source = """fn echo(x:u64)->u64 requires x>0; ensures result==x; {x}
fn flag(x:bool)->bool requires x; {true}
fn high(x:u64)->u64 {18446744073709551615}
fn byte(x:u8)->u8 {255}"""
        image = self.linux_arm64_image(source, "sharedlib", "libprogram.so", 3)
        library = self.out / "libprogram.so"
        self.linux_arm64_mappings(library, [(232, "$x"), (316, "$d"), (572, "$x"), (652, "$d")])
        exports = run("readelf", "-WsD", library, check=True).stdout
        null_check = "610000b520008052c0035fd6"
        byte_check = null_check + "021c0012c30000106068623860000035"
        expected = {
            "gilt_abi_version": (232, "20008052c0035fd6", b""),
            "gilt_v1_echo": (240, null_check + "600000b540008052c0035fd6200000f900008052c0035fd6", b""),
            "gilt_v1_flag": (276, byte_check + "2200805222000039c0035fd6", b"\x02\x00" + bytes([1])*254),
            "gilt_v1_high": (572, null_check + "e0ff9fd2e0ffbff2e0ffdff2e0fffff2200000f900008052c0035fd6", b""),
            "gilt_v1_byte": (612, byte_check + "e21f805222000039c0035fd6", bytes(256)),
        }
        rows = [line.split() for line in exports.splitlines() if "FUNC" in line]
        self.assertEqual([row[7] for row in rows], list(expected))
        for row in rows:
            with self.subTest(symbol=row[7]):
                address, instructions, table = expected[row[7]]
                code = bytes.fromhex(instructions)
                self.assertEqual(row[3:7], ["FUNC", "GLOBAL", "DEFAULT", "1"])
                self.assertEqual((int(row[1], 16), int(row[2])), (address, len(code)))
                self.assertEqual(image[address:address+len(code)+len(table)], code + table)
        self.assertIn("uint32_t gilt_abi_version(void);", (self.out / "program.h").read_text())
        self.assertIn("int32_t gilt_v1_echo(uint64_t input, uint64_t *output);", (self.out / "program.h").read_text())

    def test_linux_arm64_staticlib_diagnostic(self):
        self.source.write_text("fn echo(x:u8)->u8 {x}")
        self.trusted.write_bytes(self.source.read_bytes())
        args = (self.tool, "build", self.source, "--baseline", self.trusted, "--target",
                "linux-arm64", "--emit", "staticlib", "--out", self.out)
        human = run(*args)
        structured = run(*args, "--json")
        self.assertEqual((human.returncode, structured.returncode), (2, 2))
        diagnostic, = json.loads(structured.stdout)["diagnostics"]
        self.assertEqual(diagnostic["code"], "unsupported-target")
        self.assertIn(diagnostic["message"], human.stderr)
        for option in ("--target linux-arm64", "--backend direct", "--emit exe|object|sharedlib"):
            self.assertIn(option, diagnostic["message"])
        self.assertFalse(self.out.exists())

    def test_linux_arm64_refusals(self):
        byte = "fn echo(x:u8)->u8 {x}"
        wide = "fn echo(x:u64)->u64 requires x>1; {x}"
        self.trusted.write_bytes((ROOT / "tests/invert-reviewed.gilt").read_bytes())
        self.source.write_text("fn invert(x:u8)->u8 ensures result+x==255; {x}")
        result = run(self.tool, "build", self.source, "--baseline", self.trusted,
                     "--target", "linux-arm64", "--out", self.out, "--json")
        self.assertEqual(result.returncode, 1, result)
        self.assertEqual(json.loads(result.stdout)["source_proof"]["status"], "failed")
        self.assertFalse(self.out.exists())
        for kind, source, extra in (
                ("exe", "fn echo(x:u8)->u8 requires x>0; {x}", ()),
                ("exe", "fn echo(x:u64)->u64 {x}", ()),
                ("exe", "fn echo(x:u8)->u8 {if x==0 {1} else {x}}", ()),
                ("exe", byte, ("--target", "native")),
                ("exe", byte, ("--backend", "c")),
                ("exe", byte, ("--backend", "direct", "--require-translation-validation")),
                ("staticlib", byte, ()),
                ("sharedlib", byte, ("--backend", "llvm")),
                ("sharedlib", "fn flip(x:u8)->u8 {255-x}", ()),
                ("object", byte + "\nfn yes(x:bool)->bool {true}", ()),
                ("object", "fn flag(x:u8)->bool {true}", ()),
                ("object", wide, ()), ("sharedlib", wide, ())):
            with self.subTest(kind=kind, source=source, extra=extra):
                self.trusted.write_text(source)
                self.source.write_text(source)
                result = run(self.tool, "build", self.source, "--baseline", self.trusted, "--target",
                             "linux-arm64", "--emit", kind, *extra, "--out", self.out, "--json")
                self.assertEqual(result.returncode, 2, result)
                self.assertIn("unsupported-", result.stdout)
                self.assertFalse(self.out.exists())

    @unittest.skipUnless(platform.machine() == "x86_64" and sys.platform == "linux" and shutil.which("clang"),
                         "requires Linux x86-64 and Clang")
    def test_linux_llvm_tagged_matches(self):
        reviewed = """fn flip(x:Result<u8,u64>)->Result<u64,u8> {
    match x { Err(n) => Ok(n), Ok(b) => Err(b) }
}
fn fallback(x:Option<bool>)->Result<bool,u8> {
    match x { None => Err(42), Some(b) => Ok(b) }
}
fn clear(x:Option<u8>)->Option<u8> {match x {Some(n)=>None, None=>Some(5)}}
"""
        self.trusted.write_text(reviewed)
        self.source.write_text(reviewed)
        self.check_shared_client("llvm", ["gilt_abi_version", "gilt_v1_clear", "gilt_v1_fallback", "gilt_v1_flip"], """
#include <string.h>
typedef gilt_tagged_v1 value;
int main(void) {
    value out = {1,{0},17}, before = out;
    if (gilt_abi_version() != 1) return 1;
    if (gilt_v1_flip((value){0,{0},256}, &out) != 1 || memcmp(&out,&before,16)) return 2;
    if (gilt_v1_fallback((value){1,{0},2}, &out) != 1 || memcmp(&out,&before,16)) return 3;
    if (gilt_v1_fallback((value){0}, &out) || memcmp(&out,&(value){1,{0},42},16)) return 4;
    if (gilt_v1_fallback((value){1,{0},1}, &out) || out.tag || out.payload != 1) return 5;
    if (gilt_v1_flip((value){1,{0},UINT64_MAX}, &out) || out.tag || out.payload != UINT64_MAX) return 6;
    for (int i = 0; i < 256; ++i) {
        if (gilt_v1_flip((value){0,{0},i}, &out) || out.tag != 1 || out.payload != i) return 7;
        if (gilt_v1_clear((value){1,{0},i}, &out) || memcmp(&out,&(value){0},16)) return 8;
    }
    return gilt_v1_clear((value){0}, &out) || out.tag != 1 || out.payload != 5;
}
""")

    @unittest.skipUnless(platform.machine() == "x86_64" and sys.platform == "linux", "requires Linux x86-64")
    def test_linux_c_scalar_calls(self):
        reviewed = """fn difference(a:i8,b:i8)->i16 {convert<i16>(a)-convert<i16>(b)}
fn divide(a:u64,b:u64)->u64 requires b>0; {a/b}
fn c_v1_divide(x:u64)->u64 {divide(x,2)}
"""
        self.trusted.write_text(reviewed)
        self.source.write_text(reviewed)
        self.check_shared_client("c", ["gilt_c_v1_c_v1_divide", "gilt_c_v1_difference", "gilt_c_v1_divide"], """
int main(void) {
    int64_t delta = 9;
    uint64_t out = 17;
    if (gilt_c_v1_difference(-129,0,&delta) != 1 || delta != 9) return 1;
    if (gilt_c_v1_difference(0,128,&delta) != 1 || delta != 9) return 2;
    if (gilt_c_v1_divide(1,1,0) != 1) return 3;
    if (gilt_c_v1_divide(1,0,&out) != 3 || out != 17) return 4;
    if (gilt_c_v1_divide(UINT64_MAX,3,&out) || out != 6148914691236517205ULL) return 5;
    if (gilt_c_v1_c_v1_divide(19,&out) || out != 9) return 7;
    for (int a = -128; a <= 127; ++a)
        for (int b = -128; b <= 127; ++b)
            if (gilt_c_v1_difference(a,b,&delta) || delta != a-b) return 6;
    return 0;
}
""")

    @unittest.skipUnless(platform.machine() == "x86_64" and sys.platform == "linux" and shutil.which("clang"),
                         "requires Linux x86-64 and Clang")
    def test_linux_llvm_scalar_calls(self):
        reviewed = """fn gap(a:u8,b:u8)->u8 {if a>b {a-b} else {b-a}}
fn near(a:u8,b:u8)->bool {gap(a,b)<3}
fn adjust(a:i8,b:i8)->i16 {convert<i16>(a)+convert<i16>(b)}
fn quotient(a:u64,b:u64)->u64 {if b==0 {0} else {a/b}}
"""
        self.trusted.write_text(reviewed)
        self.source.write_text(reviewed)
        run(self.tool, "build", self.source, "--baseline", self.trusted, "--backend",
            "llvm", "--out", self.out, "--json", check=True, env=dict(os.environ, CC="/bin/false"))
        rebuilt = self.work / "rebuilt"
        run("clang", "-O0", self.out / "program.ll", "-o", rebuilt, check=True)
        for binary in (self.out / "program", rebuilt):
            valid = f"0 1 255\n0 12 3\n1 2 4\n1 3 6\n2 -128 -128\n3 {MAX} 2\n"
            for bad, status in (("", 0), ("0 1", 4), ("2 0 128", 4), ("3 1 -1", 4)):
                result = run(binary, input=valid + bad)
                self.assertEqual((result.returncode, result.stdout),
                                 (status, "254\n9\n1\n0\n-256\n9223372036854775807\n"))

    def windows_build(self, target, source, *options, reviewed):
        self.trusted.write_text(reviewed)
        self.source.write_text(source)
        return run(self.tool, "build", self.source, "--baseline", self.trusted,
                   "--target", target, *options, "--out", self.out, "--json")

    def test_cross_build_expression_locations(self):
        source = "fn f(x:u8)->u8 ensures result==x; {x}"
        for target in ("macos-arm64", "windows-x86_64"):
            for expression, flags in (("x>0", ()), ("x>=1", ("--emit", "sharedlib")),
                                      ("x+0", ("--emit", "sharedlib")), ("x+0", ())):
                if target == "macos-arm64" and not flags and expression == "x+0":
                    expression = "if x==0 {0} else {x}"
                with self.subTest(target=target, expression=expression, flags=flags):
                    reviewed = source
                    if expression.startswith("x>"):
                        reviewed = source.replace("ensures", f"requires {expression}; ensures")
                    candidate = reviewed if reviewed != source else source.replace("{x}", "{" + expression + "}")
                    self.source.write_text(candidate)
                    self.trusted.write_text(reviewed)
                    rejected = "x==0" if expression.startswith("if ") else expression
                    start = candidate.index(rejected)
                    end = start + len(rejected)
                    args = (self.tool, "build", self.source, "--baseline", self.trusted,
                            "--target", target, *flags, "--out", self.out)
                    result = run(*args, "--json")
                    self.assertEqual(result.returncode, 2, result)
                    report = json.loads(result.stdout)
                    self.assertEqual(report["code"], "unsupported-backend")
                    diagnostic, = report["diagnostics"]
                    self.assertEqual((diagnostic["source"], diagnostic["start"], diagnostic["end"],
                                      diagnostic["expression"]), (str(self.source), start, end, rejected))
                    human = run(*args)
                    self.assertEqual(human.returncode, 2)
                    self.assertIn(f"{self.source}:", human.stderr)
                    self.assertIn(f"at bytes {start}..{end}: {rejected}", human.stderr)
                    self.assertFalse(self.out.exists())

    def test_windows_project(self):
        run(self.tool, "init", cwd=self.work, check=True)
        name = "src/main.gilt"
        (self.work / name).write_bytes((ROOT / "tests/fixed-reviewed.gilt").read_bytes())
        run(self.tool, "baseline", name, "--out", "review.json", cwd=self.work, check=True)
        baseline = json.loads((self.work / "review.json").read_text())
        (self.work / "contracts.json").write_text(json.dumps({name: baseline}))
        (self.work / name).write_text("fn fixed(x:u8)->u8 ensures result==213; {213}")
        for arch, machine in (("x86_64", 0x8664), ("arm64", 0xaa64)):
            target = "windows-" + arch
            out = self.work / target
            args = (self.tool, "--cli-version", "2", "build", ".", "--target", target, "--out", out)
            result = run(*args, "--jsonl", cwd=self.work, check=True)
            events = [json.loads(line) for line in result.stdout.splitlines()]
            artifact, = [e["result"] for e in events if e.get("result", {}).get("phase") == "artifact"]
            self.assertEqual(artifact["target"], target)
            image = (out / name / "program.exe").read_bytes()
            pe, = struct.unpack_from("<I", image, 60)
            self.assertEqual(struct.unpack_from("<4sH", image, pe), (b"PE\0\0", machine))
            failed = run(*args[:-1], self.out, "--target", "native", "--json", cwd=self.work)
            self.assertEqual(failed.returncode, 2, failed)
            self.assertFalse(self.out.exists())
            self.assertEqual(run(*args, "--json", cwd=self.work).returncode, 2)
            self.assertEqual((out / name / "program.exe").read_bytes(), image)

    def test_windows_refusals(self):
        source = "fn f(x:u8)->u8 ensures result==x; {x}"
        for arch, options in (("x86_64", ["--emit", "staticlib"]),
                              ("arm64", ["--emit", "sharedlib", "--backend", "llvm"]),
                              ("x86_64", ["--emit", "sharedlib", "--backend", "direct"]),
                              ("x86_64", ["--backend", "c"]),
                              ("arm64", ["--backend", "llvm"]),
                              ("arm64", ["--target", "native"]),
                              ("x86_64", ["--backend", "direct", "--require-translation-validation"])):
            with self.subTest(arch=arch, options=options):
                result = self.windows_build("windows-" + arch, source, *options, reviewed=source)
                self.assertEqual(result.returncode, 2, result)
                self.assertEqual(json.loads(result.stdout)["diagnostics"][0]["code"], "unsupported-target")
                self.assertFalse(self.out.exists())
        guarded = source.replace("ensures", "requires x>0; ensures")
        for reviewed, candidate in ((source, source.replace("{x}", "{x+0}")), (guarded, guarded)):
            result = self.windows_build("windows-arm64", candidate, reviewed=reviewed)
            self.assertEqual(result.returncode, 2, result)
            self.assertEqual(json.loads(result.stdout)["code"], "unsupported-backend")
            self.assertFalse(self.out.exists())
        faulty = self.windows_build("windows-x86_64", source.replace("{x}", "{0}"), reviewed=source)
        self.assertNotEqual(faulty.returncode, 0)
        self.assertFalse(self.out.exists())

    @unittest.skipUnless(shutil.which("llvm-readobj"), "requires llvm-readobj")
    def test_windows_console(self):
        for arch, machine, abi in (("x86_64", "AMD64", "x86_64-windows"),
                                   ("arm64", "ARM64", "aarch64-windows")):
            target = "windows-" + arch
            for ty, value in (("u8", "x"), ("u64", str(MAX)), ("u64", "x"), ("u8", "213")):
                with self.subTest(target=target, ty=ty, value=value):
                    self.out = self.work / f"{target}-{ty}-{value}"
                    contract = f"fn f(x:{ty})->{ty} ensures result=={value};"
                    result = self.windows_build(target, contract + f" {{{value}}}", "--backend", "direct",
                                                reviewed=contract + f" {{{value}+0}}")
                    self.assertEqual(result.returncode, 0, result)
                    artifact, = json.loads(result.stdout)["artifacts"]
                    self.assertEqual((artifact["target"], artifact["abi"]), (target, abi))
                    for field in ("execution", "translation_validation", "startup"):
                        self.assertEqual(artifact[field], "not-run")
                    exe = self.out / "program.exe"
                    image = exe.read_bytes()
                    self.assertEqual(artifact["sha256"], hashlib.sha256(image).hexdigest())
                    pe, = struct.unpack_from("<I", image, 60)
                    optional, = struct.unpack_from("<H", image, pe + 20)
                    data = pe + 24 + optional + 40
                    self.assertEqual(image[data:data+6], b".idata")
                    rva, size, offset = struct.unpack_from("<III", image, data + 12)
                    self.assertEqual(rva, 0x2000)
                    self.assertGreaterEqual(size, 0xe0)
                    self.assertEqual(struct.unpack_from("<QQQ", image, offset + 0xc8),
                                     (255 if ty == "u8" else MAX, int(value != "x"),
                                      256 if value == "x" else int(value)))
                    headers = run("llvm-readobj", "--file-headers", "--coff-imports", exe, check=True).stdout
                    for name in ("IMAGE_FILE_MACHINE_" + machine, "IMAGE_SUBSYSTEM_WINDOWS_CUI",
                                 "msvcrt.dll", "getchar", "printf", "exit"):
                        self.assertIn(name, headers)
                    shutil.rmtree(self.out)

    @unittest.skipUnless(shutil.which("clang") and shutil.which("llvm-objcopy"), "requires Clang and llvm-objcopy")
    def test_windows_console_instructions(self):
        source = "fn echo(x:u64)->u64 ensures result==x; {x}"
        for arch, triple in (("x86_64", "x86_64-linux"), ("arm64", "aarch64-linux")):
            with self.subTest(arch=arch):
                result = self.windows_build("windows-" + arch, source,
                                            reviewed=(ROOT / "tests/echo-reviewed.gilt").read_text())
                self.assertEqual(result.returncode, 0, result)
                run("clang", "--target=" + triple, "-c", ROOT / f"tests/windows_console/{arch}.s",
                    "-o", "console.o", cwd=self.work, check=True)
                run("llvm-objcopy", "-O", "binary", "-j", ".text", "console.o", "console.bin",
                    cwd=self.work, check=True)
                exe = (self.out / "program.exe").read_bytes()
                pe = int.from_bytes(exe[60:64], "little")
                text = pe + 24 + int.from_bytes(exe[pe+20:pe+22], "little")
                self.assertEqual(exe[text:text+5], b".text")
                offset = int.from_bytes(exe[text+20:text+24], "little")
                self.assertEqual(exe[offset:offset+512], (self.work / "console.bin").read_bytes()[:512])
                shutil.rmtree(self.out)

    @unittest.skipUnless(all(shutil.which(tool) for tool in ("clang", "lld-link", "llvm-readobj")),
                         "requires Clang, lld-link and llvm-readobj")
    def test_windows_dll(self):
        source = "fn flag(x: bool) -> bool requires x; ensures result; { x }"
        result = self.windows_build("windows-x86_64", source, "--emit", "sharedlib",
                                    reviewed=(ROOT / "tests/flag-reviewed.gilt").read_text())
        self.assertEqual(result.returncode, 0, result)
        report = json.loads(result.stdout)
        self.assertEqual(report["source_proof"]["status"], "passed")
        self.assertEqual([a["path"] for a in report["artifacts"]], ["program.dll", "program.lib", "program.h"])
        for artifact in report["artifacts"]:
            self.assertEqual(artifact["target"], "windows-x86_64")
            self.assertEqual(artifact["backend"], "llvm")
            self.assertEqual(artifact["abi"], "x86_64-windows-gilt-v1")
            self.assertEqual(artifact["execution"], "not-run")
            data = (self.out / artifact["path"]).read_bytes()
            self.assertEqual(artifact["sha256"], hashlib.sha256(data).hexdigest())
        exports = run("llvm-readobj", "--coff-exports", self.out / "program.dll", check=True).stdout
        run("clang", "--target=x86_64-pc-windows-msvc", "-ffreestanding", "-I", self.out, "-c",
            ROOT / "tests/windows_dll/client.c", "-o", "client.obj", cwd=self.work, check=True)
        run("lld-link", "/entry:main", "/subsystem:console", "/nodefaultlib", "client.obj",
            "app/program.lib", cwd=self.work, check=True)
        imports = run("llvm-readobj", "--coff-imports", self.work / "client.exe", check=True).stdout
        self.assertIn("Name: program.dll", imports)
        for symbol in ("gilt_abi_version", "gilt_v1_flag"):
            self.assertIn("Name: " + symbol, exports)
            self.assertIn("Symbol: " + symbol, imports)

    @unittest.skipUnless(all(map(shutil.which, ("clang", "ld64.lld", "lld-link"))),
                         "requires Clang and both cross-linkers")
    def test_truncated_link_products(self):
        source = "fn flag(x:bool)->bool requires x; ensures result; {x}"
        self.source.write_text(source)
        self.trusted.write_bytes((ROOT / "tests/flag-reviewed.gilt").read_bytes())
        for target, tool, product, size in (
                ("macos-arm64", "ld64.lld", "image", 32),
                ("windows-x86_64", "lld-link", "out", 1),
                ("windows-x86_64", "lld-link", "implib", 1)):
            with self.subTest(target=target, product=product):
                real = shutil.which(tool)
                wrapper = self.work / tool
                wrapper.write_text(f"""#!/bin/sh
set -e
"{real}" "$@"
for arg do
    case "$arg" in
        /out:*) out=${{arg#/out:}} ;;
        /implib:*) implib=${{arg#/implib:}} ;;
        *) image=$arg ;;
    esac
done
truncate -s {size} "${product}"
touch "{self.work}/truncated"
""")
                wrapper.chmod(0o700)
                env = dict(os.environ, PATH=f"{self.work}:{os.environ['PATH']}")
                args = (self.tool, "build", self.source, "--baseline", self.trusted, "--target",
                        target, "--emit", "sharedlib", "--out", self.work / product, "--json")
                result = run(*args, env=env)
                (self.work / "truncated").unlink()
                self.assertEqual(result.returncode, 2, result)
                self.assertFalse((self.work / product).exists())
                (self.work / product).mkdir()
                prior = self.work / product / "build.json"
                prior.write_bytes(b"prior")
                self.assertEqual(run(*args, env=env).returncode, 2)
                self.assertEqual(list(prior.parent.iterdir()), [prior])
                self.assertEqual(prior.read_bytes(), b"prior")

    def test_stage_compacts_long_variable_names(self):
        long_name = "input_" + "a" * 64
        self.source.write_text(
            f"program {{ let {long_name} = 7; let {long_name}b = 3; let v0 = 0;\n"
            + f"v0 = v0 + {long_name} - {long_name}b;\n" * 500
            + 'print("v0"); print(v0); }')
        self.assertGreater(self.source.stat().st_size, 65536)
        compact = run(self.tool.parent / "project", "compact-stage", self.source, check=True).stdout
        self.assertLess(len(compact), 65536)
        self.source.write_text(compact)
        output = run(self.tool.parent / "compiler", self.source, "c", check=True).stdout
        run("gcc", "-include", self.tool.parent / "runtime.c", "-x", "c", "-", "-o", self.out,
            input=output, check=True)
        self.assertEqual(run(self.out, check=True).stdout, "v0\n2000\n")

    @unittest.skipUnless(all(map(shutil.which, MAC_TOOLS)), "requires macOS cross tools")
    def test_macos_project(self):
        run(self.tool, "init", cwd=self.work, check=True)
        name = "src/main.gilt"
        (self.work / name).write_bytes((ROOT / "tests/invert-reviewed.gilt").read_bytes())
        run(self.tool, "baseline", name, "--out", "review.json", cwd=self.work, check=True)
        baseline = json.loads((self.work / "review.json").read_text())
        (self.work / "contracts.json").write_text(json.dumps({name: baseline}))
        args = (self.tool, "--cli-version", "2", "build", ".", "--target", "macos-arm64",
                "--out", self.out, "--jsonl")
        result = run(*args, cwd=self.work, check=True)
        events = [json.loads(line) for line in result.stdout.splitlines()]
        artifact, = [e["result"] for e in events if e.get("result", {}).get("phase") == "artifact"]
        self.assertEqual(artifact["target"], "macos-arm64")
        self.out /= name
        self.check_macho("program", 12, 2)

    @unittest.skipUnless(all(map(shutil.which, MAC_TOOLS)), "requires macOS cross tools")
    def test_macos_direct_executables(self):
        self.trusted.write_bytes((ROOT / "tests/invert-reviewed.gilt").read_bytes())
        self.source.write_text("fn invert(x:u8)->u8 ensures result+x==255; {255-x}")
        for target, cpu, abi, instruction in (
                ("macos-x86_64", 7, "x86_64-apple-darwin", "syscall"),
                ("macos-arm64", 12, "aarch64-apple-darwin", "svc")):
            with self.subTest(target=target):
                self.out = self.work / target
                args = (self.tool, "build", self.source, "--baseline", self.trusted, "--target",
                        target, "--backend", "direct", "--emit", "exe", "--out", self.out, "--json")
                report = json.loads(run(*args, check=True).stdout)
                self.assertEqual(report["source_proof"]["status"], "passed")
                artifact, = report["artifacts"]
                self.check_macos_artifact(artifact, target, "direct", abi)
                self.assertEqual(artifact["startup"], "not-run")
                self.check_macho("program", cpu, 2)
                dump = run("llvm-objdump", "-d", self.out / "program", check=True).stdout
                self.assertIn(instruction, dump)
                self.assertIn("<_main>", dump)
                if cpu == 7:
                    self.assertRegex(dump, r"movabsq\s+\$(0xff|255), %rax")
                    self.assertRegex(dump, r"subq\s+%rcx, %rax")
                else:
                    self.assertRegex(dump, r"mov\s+x3, #(0xff|255)")
                    self.assertRegex(dump, r"sub\s+x3, x9, x3")
        self.source.write_text("fn invert(x:u8)->u8 ensures result+x==255; {x}")
        failed = run(*args[:-2], self.work / "failed", "--json")
        self.assertEqual(failed.returncode, 1, failed)
        self.assertFalse((self.work / "failed").exists())

    @unittest.skipUnless(all(map(shutil.which, MAC_TOOLS)), "requires macOS cross tools")
    def test_macos_llvm_dylib(self):
        source = "fn flag(x:bool)->bool requires x; ensures result; {x}"
        self.trusted.write_bytes((ROOT / "tests/flag-reviewed.gilt").read_bytes())
        self.source.write_text(source)
        args = (self.tool, "build", self.source, "--baseline", self.trusted, "--target",
                "macos-arm64", "--backend", "llvm", "--emit", "sharedlib", "--out", self.out, "--json")
        report = json.loads(run(*args, check=True).stdout)
        self.assertEqual(report["source_proof"]["status"], "passed")
        self.assertEqual([a["path"] for a in report["artifacts"]], ["libprogram.dylib", "program.h"])
        for artifact in report["artifacts"]:
            self.check_macos_artifact(artifact, "macos-arm64", "llvm", "aarch64-apple-darwin-gilt-v1")
        run("clang", "-Wno-override-module", "-I", self.out, ROOT / "tests/windows_dll/client.c",
            self.out / "program.ll", "-o", "host-client", cwd=self.work, check=True)
        run(self.work / "host-client", check=True)
        run("clang", "--target=arm64-apple-macos11", "-Werror=override-module", "-c",
            "program.ll", "-o", "rebuilt.o", cwd=self.out, check=True)
        for path, kind in (("rebuilt.o", 1), ("libprogram.dylib", 6)):
            self.check_macho(path, 12, kind)
            symbols = run("llvm-nm", "-gUj", self.out / path, check=True).stdout.split()
            self.assertEqual(sorted(symbols), ["_gilt_abi_version", "_gilt_v1_flag"])
        client = """#include "program.h"
int call(uint8_t x, uint8_t *out) {
    return gilt_abi_version() == 1 ? gilt_v1_flag(x, out) : -1;
}
"""
        run("clang", "--target=arm64-apple-macos11", "-ffreestanding", "-Werror", "-c",
            "-x", "c", "-", "-o", "client.o", cwd=self.out, input=client, check=True)
        run("ld64.lld", "-arch", "arm64", "-platform_version", "macos", "11.0", "11.0",
            "-fixup_chains", "-dylib", "client.o", "libprogram.dylib", "-o", "client.dylib",
            cwd=self.out, check=True)
        self.check_macho("client.dylib", 12, 6)
        default = self.work / "default"
        selected = run(*args[:7], "--emit", "sharedlib", "--out", default, "--json", check=True)
        self.assertEqual(json.loads(selected.stdout)["artifacts"][0]["backend"], "llvm")
        self.assertEqual((default / "program.ll").read_bytes(), (self.out / "program.ll").read_bytes())
        bin_dir = self.work / "bin"
        bin_dir.mkdir()
        (bin_dir / "clang").symlink_to(shutil.which("clang"))
        env = dict(os.environ, PATH=str(bin_dir), GILT_Z3=shutil.which(os.environ.get("GILT_Z3", "z3")))
        rejected = self.work / "rejected"
        result = run(*args[:-2], rejected, "--json", env=env)
        self.assertEqual(result.returncode, 2, result)
        self.assertIn("missing ld64.lld", json.loads(result.stdout)["error"])
        self.assertFalse(rejected.exists())
        linker = bin_dir / "ld64.lld"
        linker.write_text('#!/bin/sh\nfor output do :; done\n/bin/cp "$OBJECT" "$output"\n')
        linker.chmod(0o700)
        result = run(*args[:-2], rejected, "--json", env=env | {"OBJECT": str(self.out / "rebuilt.o")})
        self.assertEqual(result.returncode, 2, result)
        self.assertIn("invalid Mach-O image", json.loads(result.stdout)["error"])
        self.assertFalse(rejected.exists())

    def check_macos_artifact(self, artifact, target, backend, abi):
        self.assertEqual((artifact["target"], artifact["backend"], artifact["abi"]), (target, backend, abi))
        self.assertEqual((artifact["execution"], artifact["translation_validation"]), ("not-run", "not-run"))
        data = (self.out / artifact["path"]).read_bytes()
        self.assertEqual(artifact["sha256"], hashlib.sha256(data).hexdigest())

    def check_macho(self, name, cpu, kind):
        path = self.out / name
        image = path.read_bytes()
        self.assertEqual(image[:8], b"\xcf\xfa\xed\xfe" + bytes([cpu, 0, 0, 1]))
        self.assertEqual(int.from_bytes(image[12:16], "little"), kind)
        dump = run("llvm-objdump", "--macho", "--private-headers", path, check=True).stdout
        self.assertIn("sectname __text", dump)
        self.assertIn("platform macos", dump.lower())
        if kind != 1 and name != "client.dylib":
            self.assertIn("/usr/lib/libSystem.B.dylib", dump)
            self.assertIn("LC_CODE_SIGNATURE", dump)

    def test_macos_targets(self):
        listing = run(self.tool, "build", "--list-targets", check=True).stdout
        for combination in ("macos-arm64 exe direct", "macos-x86_64 exe direct",
                            "macos-arm64 sharedlib llvm"):
            self.assertIn(combination, listing)
        for other in ("windows-arm64", "windows-x86_64", "native", "linux-arm64", "all"):
            result = run(self.tool, "build", self.source, "--baseline", self.trusted,
                         "--target", "macos-arm64", "--target", other, "--out", self.out, "--json")
            self.assertEqual(result.returncode, 2, result)
            self.assertEqual(json.loads(result.stdout)["diagnostics"][0]["code"], "unsupported-target")
            self.assertFalse(self.out.exists())
        for target, backend, emit in (
                ("macos-arm64", "direct", "staticlib"), ("macos-x86_64", "llvm", "sharedlib"),
                ("macos-arm64", "direct", "sharedlib"), ("macos-arm64", "llvm", "exe"),
                ("macos-x86_64", "c", "exe"), ("macos-arm64", "direct", "object")):
            result = run(self.tool, "build", self.source, "--baseline", self.trusted,
                         "--target", target, "--backend", backend, "--emit", emit,
                         "--out", self.out, "--json")
            self.assertEqual(result.returncode, 2, result)
            self.assertEqual(json.loads(result.stdout)["diagnostics"][0]["code"], "unsupported-target")
            self.assertFalse(self.out.exists())
        env = dict(os.environ, PATH=str(self.work), GILT_Z3=shutil.which(os.environ.get("GILT_Z3", "z3")))
        listing = run(self.tool, "build", "--list-targets", env=env, check=True).stdout
        self.assertIn("macos-arm64 sharedlib llvm missing clang, missing ld64.lld", listing)
        self.trusted.write_bytes((ROOT / "tests/invert-reviewed.gilt").read_bytes())
        self.source.write_bytes(self.trusted.read_bytes())
        args = (self.tool, "build", self.source, "--baseline", self.trusted, "--target",
                "macos-x86_64", "--out", self.out, "--json")
        failed = run(*args, env=env)
        self.assertEqual(failed.returncode, 2, failed)
        self.assertIn("missing clang", json.loads(failed.stdout)["error"])
        self.assertFalse(self.out.exists())
        for emit, source in (
                ("exe", "fn echo(x:u8)->u8 requires x>0; ensures result==x; {x}"),
                ("exe", "fn flag(x:bool)->bool ensures result==x; {x}"),
                ("sharedlib", "fn maybe(x:Option<u8>)->Option<u8> {x}"),
                ("sharedlib", "fn invert(x:u8)->u8 ensures result+x==255; {255-x}")):
            self.source.write_text(source)
            self.trusted.write_text(source)
            result = run(*args[:6], "macos-arm64", "--emit", emit, "--out", self.out, "--json")
            self.assertEqual(result.returncode, 2, result)
            self.assertEqual(json.loads(result.stdout)["code"], "unsupported-backend")
            self.assertFalse(self.out.exists())

    @unittest.skipUnless(platform.machine() == "x86_64" and sys.platform == "linux", "requires Linux x86-64")
    def test_native_backend_refusals(self):
        for backend, emit, source in (
                ("llvm", "exe", "fn lower(x:u8)->u8 requires x>0; ensures result==x; {x}"),
                ("llvm", "exe", "fn echo(x:Option<u8>)->Option<u8> {x}"),
                ("llvm", "sharedlib", "fn echo(x:u8)->u8 ensures result==x; {x}"),
                ("llvm", "sharedlib", "fn pick(x:Option<u8>,y:Option<u8>)->Option<u8> {y}"),
                ("llvm", "sharedlib", "fn swap(x:Option<u8>)->Option<u8> "
                 "{match x {Some(n)=>Some(255-n), None=>None}}"),
                ("c", "sharedlib", "fn maybe(x:Option<u8>)->Option<u8> {x}")):
            with self.subTest(backend=backend, emit=emit):
                self.trusted.write_text(source)
                self.source.write_text(source)
                result = run(self.tool, "build", self.source, "--baseline", self.trusted, "--backend",
                             backend, "--emit", emit, "--out", self.out, "--json")
                self.assertEqual(result.returncode, 2, result)
                self.assertEqual(json.loads(result.stdout)["code"], "unsupported-backend")
                self.assertFalse(self.out.exists())

    @unittest.skipUnless(platform.machine() == "x86_64" and sys.platform == "linux", "requires Linux x86-64")
    def test_native_c_sharedlib(self):
        reviewed = ("fn echo(x:u8)->u8 ensures result==x; {x}\n"
                    "fn flag(x:bool)->bool ensures result; {true}\n")
        self.trusted.write_text(reviewed)
        self.source.write_text(reviewed)
        self.check_shared_client("c", ["gilt_c_v1_echo", "gilt_c_v1_flag"], """
int main(void) {
    uint64_t out = 17;
    if (gilt_c_v1_echo(0,0) != 1 || gilt_c_v1_echo(256,&out) != 1 || out != 17) return 1;
    if (gilt_c_v1_flag(2,&out) != 1 || out != 17) return 2;
    if (gilt_c_v1_flag(0,&out) || out != 1) return 3;
    for (int i = 0; i < 256; ++i) {
        out = UINT64_MAX;
        if (gilt_c_v1_echo(i,&out) || out != i) return 4;
    }
    return 0;
}
""")

    @unittest.skipUnless(platform.machine() == "x86_64" and sys.platform == "linux" and shutil.which("clang"),
                         "requires Linux x86-64 and Clang")
    def test_native_llvm_sharedlib(self):
        reviewed = ("fn maybe(x:Option<u8>)->Option<u8> {x}\n"
                    "fn reply(x:Result<bool,u64>)->Result<bool,u64> {x}\n")
        self.trusted.write_text(reviewed)
        self.source.write_text(reviewed)
        self.check_shared_client("llvm", ["gilt_abi_version", "gilt_v1_maybe", "gilt_v1_reply"], """
#include <string.h>
_Static_assert(sizeof(gilt_tagged_v1) == 16 && _Alignof(gilt_tagged_v1) == 8, "layout");
int main(void) {
    if (gilt_abi_version() != 1) return 1;
    gilt_tagged_v1 out = {1,{0},17}, before = out;
    gilt_tagged_v1 bad[] = {{2,{0},0},{1,{1},1},{0,{0},1},{1,{0},256}};
    for (int i = 0; i < 4; ++i)
        if (gilt_v1_maybe(bad[i], &out) != 1 || memcmp(&out,&before,16)) return 2;
    if (gilt_v1_maybe(before, NULL) != 1) return 3;
    for (int i = -1; i < 256; ++i) {
        gilt_tagged_v1 in = {i >= 0,{0},i < 0 ? 0 : i};
        if (gilt_v1_maybe(in, &out) || memcmp(&out,&in,16)) return 4;
    }
    gilt_tagged_v1 wide = {1,{0},UINT64_MAX};
    return gilt_v1_reply(wide,&out) || memcmp(&out,&wide,16);
}
""")
        self.assertFalse((self.out / "program.c").exists())
        self.assertTrue((self.out / "program.ll").is_file())

    def check_shared_client(self, backend, symbols, client):
        args = (self.tool, "build", self.source, "--baseline", self.trusted, "--backend",
                backend, "--emit", "sharedlib", "--out", self.out, "--json")
        report = json.loads(run(*args, check=True).stdout)
        self.assertEqual(report["source_proof"]["status"], "passed")
        self.assertEqual([a["path"] for a in report["artifacts"]], ["libprogram.so", "program.h"])
        abi = "gilt-v1" if backend == "llvm" else "gilt-c-v1"
        for artifact in report["artifacts"]:
            self.assertEqual(artifact["backend"], backend)
            self.assertEqual(artifact["abi"], "x86_64-linux-sysv-" + abi)
            self.assertEqual(artifact["execution"], "not-run")
            data = (self.out / artifact["path"]).read_bytes()
            self.assertEqual(artifact["sha256"], hashlib.sha256(data).hexdigest())
        library = self.out / "libprogram.so"
        exports = run("nm", "-D", "--defined-only", library, check=True).stdout
        self.assertEqual(sorted(line.split()[-1] for line in exports.splitlines()), symbols)
        self.assertNotIn("TEXTREL", run("readelf", "-d", library, check=True).stdout)
        run("gcc", "-std=c11", "-Werror", "-x", "c", "-", "-x", "none", "./libprogram.so",
            "-o", "host", cwd=self.out, input='#include "program.h"\n' + client, check=True)
        run("./host", cwd=self.out, check=True)

    @unittest.skipUnless(platform.machine() == "x86_64" and sys.platform == "linux" and shutil.which("clang"),
                         "requires Linux x86-64 and Clang")
    def test_native_llvm_executable(self):
        reviewed = ("fn echo(x:u8)->u8 ensures result==x; {x}\n"
                    "fn flag(x:bool)->bool ensures result; {true}\n")
        self.trusted.write_text(reviewed)
        self.source.write_text(reviewed)
        args = (self.tool, "build", self.source, "--baseline", self.trusted, "--backend",
                "llvm", "--emit", "exe", "--out", self.out, "--json")
        report = json.loads(run(*args, check=True, env=dict(os.environ, CC="/bin/false")).stdout)
        artifact, = report["artifacts"]
        self.assertEqual((artifact["backend"], artifact["startup"]), ("llvm", "passed"))
        self.assertEqual(report["source_proof"]["status"], "passed")
        rebuilt = self.work / "rebuilt"
        run("clang", "--target=x86_64-linux-gnu", "-Werror=override-module",
            self.out / "program.ll", "-o", rebuilt, check=True)
        for binary in (self.out / "program", rebuilt):
            for bad in ("2 0", "0 256", "0", "1 2", "0 1x", "0 -1"):
                result = run(binary, input="0 0\n0 255\n1 0\n" + bad)
                self.assertEqual((result.returncode, result.stdout), (4, "0\n255\n1\n"))
        self.source.write_text(reviewed.replace("{x}", "{42}"))
        failed = run(*args[:-2], self.work / "failed", "--json")
        self.assertEqual(failed.returncode, 1, failed)
        self.assertFalse((self.work / "failed").exists())

    @unittest.skipUnless(platform.system() == "Linux" and platform.machine() == "x86_64",
                         "requires Linux x86-64")
    def test_native_sharedlib(self):
        reviewed = ("fn echo(x:u8)->u8 requires x>0; ensures result==x; {x}\n"
                    "fn flag(x:bool)->bool ensures result; {true}\n"
                    "fn maybe(x:Option<u8>)->Option<u8> {x}\n")
        self.trusted.write_text(reviewed)
        self.source.write_text(reviewed)
        args = (self.tool, "build", self.source, "--baseline", self.trusted,
                "--emit", "sharedlib", "--out", self.out, "--json")
        report = json.loads(run(*args, check=True).stdout)
        self.assertEqual(report["source_proof"]["status"], "passed")
        self.assertEqual(report, json.loads((self.out / "build.json").read_bytes()))
        self.assertEqual([a["path"] for a in report["artifacts"]], ["libprogram.so", "program.h"])
        for artifact in report["artifacts"]:
            self.assertEqual(artifact["abi"], "x86_64-linux-sysv-gilt-v1")
            self.assertEqual(artifact["execution"], "not-run")
            self.assertEqual(artifact["translation_validation"], "not-run")
            data = (self.out / artifact["path"]).read_bytes()
            self.assertEqual(artifact["sha256"], hashlib.sha256(data).hexdigest())
        library = self.out / "libprogram.so"
        symbols = run("nm", "-D", "--defined-only", library, check=True).stdout
        self.assertEqual(sorted(line.split()[-1] for line in symbols.splitlines()),
                         ["gilt_abi_version", "gilt_v1_echo", "gilt_v1_flag", "gilt_v1_maybe"])
        self.assertNotIn("TEXTREL", run("readelf", "-d", library, check=True).stdout)
        client = """#include "program.h"
#include <dlfcn.h>
#include <stddef.h>
#include <string.h>
typedef int32_t (*call)(uint8_t, uint8_t *);
typedef uint32_t (*version)(void);
_Static_assert(_Generic(&gilt_abi_version, version: 1), "version signature");
_Static_assert(sizeof(gilt_tagged_v1) == 16 && _Alignof(gilt_tagged_v1) == 8, "layout");
_Static_assert(offsetof(gilt_tagged_v1, payload) == 8, "payload");
int main(void) {
    void *lib = dlopen("./libprogram.so", RTLD_NOW | RTLD_LOCAL);
    if (!lib) return 1;
    version abi = dlsym(lib, "gilt_abi_version");
    if (!abi || abi() != 1) return 2;
    call echo = dlsym(lib, "gilt_v1_echo"), flag = dlsym(lib, "gilt_v1_flag");
    int32_t (*maybe)(gilt_tagged_v1, gilt_tagged_v1 *) = dlsym(lib, "gilt_v1_maybe");
    if (!echo || !flag || !maybe) return 3;
    uint8_t out = 17;
    if (echo(1,NULL) != 1 || echo(0,&out) != 2 || out != 17) return 4;
    for (int i = 2; i <= 255; ++i)
        if (flag(i,&out) != 1 || out != 17) return 5;
    for (int i = 0; i <= 1; ++i)
        if (flag(i,&out) || out != 1) return 6;
    for (int i = 255; i > 0; --i)
        if (echo(i,&out) || out != i) return 7;
    gilt_tagged_v1 value = {1,{0},17}, before = value;
    gilt_tagged_v1 bad[] = {{2,{0},0},{1,{1},1},{0,{0},1},{1,{0},256}};
    for (int i = 0; i < 4; ++i)
        if (maybe(bad[i],&value) != 1 || memcmp(&before,&value,16)) return 8;
    gilt_tagged_v1 good = {1,{0},255};
    if (maybe(good,&value) || memcmp(&good,&value,16)) return 9;
    return dlclose(lib);
}
"""
        run("gcc", "-std=c11", "-Werror", "-x", "c", "-", "-ldl", "-o", "host",
            cwd=self.out, input=client, check=True)
        run("./host", cwd=self.out, check=True)
        self.source.write_text(reviewed.replace(" {x}", " {42}", 1))
        refused = run(*args[:-2], self.work / "failed", "--json")
        self.assertEqual(refused.returncode, 1, refused)
        self.assertFalse((self.work / "failed").exists())
        other = self.work / "faulty"
        other.mkdir()
        for symbol, value, status in (("other", "x", 3), ("echo", "42", 7)):
            fault = f"""#include "program.h"
uint32_t gilt_abi_version(void) {{ return 1; }}
int32_t gilt_v1_{symbol}(uint8_t x,uint8_t *out) {{
    if (!out) return 1;
    if (!x) return 2;
    *out = {value};
    return 0;
}}
int32_t gilt_v1_flag(uint8_t x,uint8_t *out) {{
    if (x > 1) return 1;
    *out = 1;
    return 0;
}}
int32_t gilt_v1_maybe(gilt_tagged_v1 x,gilt_tagged_v1 *out) {{ return 1; }}
"""
            run("gcc", "-I", self.out, "-shared", "-fPIC", "-x", "c", "-", "-o",
                other / library.name, input=fault, check=True)
            self.assertEqual(run(self.out / "host", cwd=other).returncode, status)
        run("./host", cwd=self.out, check=True)

    @unittest.skipUnless(platform.system() == "Linux" and platform.machine() == "x86_64",
                         "requires Linux x86-64")
    def test_runtime_shared_transfer(self):
        source = ROOT / "examples/transfer_result.gilt"
        run(self.tool, "runtime", source, "--emit", "sharedlib", "--out", self.out, check=True)
        library = self.out / "libprogram.so"
        checked = run(sys.executable, ROOT / "scripts/check_transfer_native.py", library, check=True)
        self.assertEqual(json.loads(checked.stdout)["cases_checked"], 9)
        report = json.loads((self.out / "build.json").read_bytes())
        self.assertIsNone(report["source_proof"])
        self.assertEqual(report["evidence_kind"], "runtime-checks-only")
        self.assertEqual(report["source_sha256"], hashlib.sha256(source.read_bytes()).hexdigest())
        self.assertEqual(report["artifacts"][0]["execution"], "not-run")
        self.assertEqual(report["artifacts"][0]["translation_validation"], "not-run")

    def test_runtime_shared_layout(self):
        self.source.write_text("""record Item { sku: u64, count: u8 }
enum Failure { Missing, Full(Item), Locked(bool) }
record Reply { outcome: Option<Result<Item, Failure>> }
fn wrap(x: Result<Item, Failure>) -> Reply { Reply { outcome: Some(x) } }
fn count(r: Reply) -> u8 {
    match r.outcome {
        None => 0,
        Some(x) => match x {
            Ok(item) => item.count,
            Err(e) => match e { Locked(flag) => 1, Full(old) => old.count, Missing => 0 }
        }
    }
}
fn restock(item: Item) -> Item { Item { count: item.count + 1, ..item } }
""")
        run(self.tool, "runtime", self.source, "--emit", "sharedlib", "--backend", "c",
            "--out", self.out, check=True)
        client = """#include "program.h"
#include <assert.h>
#include <string.h>
_Static_assert(GILT_V2_INPUT_WORDS_wrap == 4 && GILT_V2_OUTPUT_WORDS_wrap == 5, "words");
int main(void) {
    uint64_t item[] = {UINT64_MAX,255};
    assert(gilt_v2_restock(item,2,item,2) == 2 && item[0] == UINT64_MAX && item[1] == 255);
    item[1] = 254;
    assert(!gilt_v2_restock(item,2,item,2) && item[0] == UINT64_MAX && item[1] == 255);
    uint64_t out[5], count, full[] = {1,1,UINT64_MAX,7}, expected[] = {1,1,1,UINT64_MAX,7};
    assert(!gilt_v2_wrap(full,4,out,5) && !memcmp(out,expected,sizeof out));
    assert(!gilt_v2_count(out,5,&count,1) && count == 7);
    uint64_t invalid[][4] = {{2,0,0,0},{1,3,0,0},{1,2,2,0},{0,0,256,0},
                             {1,1,0,256},{1,0,1,0},{0,0,1,1}};
    for (size_t i = 0; i < sizeof invalid / sizeof *invalid; ++i) {
        assert(gilt_v2_wrap(invalid[i],4,out,5) == 1 && !memcmp(out,expected,sizeof out));
    }
    assert(gilt_v2_wrap(NULL,4,out,5) == 1 && gilt_v2_wrap(full,4,NULL,5) == 1);
    assert(gilt_v2_wrap(full,3,out,5) == 1 && gilt_v2_wrap(full,4,out,6) == 1);
    assert(!memcmp(out,expected,sizeof out));
    uint64_t ok[] = {0,UINT64_MAX,255,0}, success[] = {1,0,UINT64_MAX,255,0};
    assert(!gilt_v2_wrap(ok,4,out,5) && !memcmp(out,success,sizeof out));
    assert(!gilt_v2_count(out,5,&count,1) && count == 255);
}
"""
        run("gcc", "-std=c11", "-Werror", "-x", "c", "-", "-x", "none", "./libprogram.so",
            "-o", "host", cwd=self.out, input=client, check=True)
        run("./host", cwd=self.out, check=True)

    def test_runtime_shared_rejections(self):
        identity = "fn identity(x:u8)->u8 {x}"
        for source, flags, expected in (
            (identity, ["--verify"], "without --verify"),
            (identity, ["--backend", "direct"], "C backend"),
            ("record Empty {} fn f(x:Empty)->Empty {x}", [], "1 to 1024"),
            ("fn f(x:u8)->u8 ensures result==0; {x}", [], "contracts"),
            ("fn f(x:u8)->u8 {f(x)}", [], "recursion"),
            ("fn f(x:i8)->i8 {x}", [], "u8"),
            ("fn f(x:u16)->u16 {x}", [], "u8"),
            ("fn f(x:u32)->u32 {x}", [], "u8"),
            ((ROOT / "examples/inventory-lookup.gilt").read_text(), [], "generic"),
        ):
            result = self.work / "lib"
            self.source.write_text(source)
            failed = run(self.tool, "runtime", self.source, "--emit", "sharedlib", "--out", result, *flags)
            self.assertEqual(failed.returncode, 2, failed)
            self.assertIn(expected, failed.stderr)
            self.assertFalse(result.exists())

    def test_named_review(self):
        source = """record Item { count: u8, active: bool }
enum Reply { Missing, Found(Item) }
fn copy(x: Reply) -> Reply ensures result == x; { x }
test expected { copy(Missing) == Missing }
"""
        expected = {"schema_version": 1, "semantics": "proof-pure-unsigned-v2", "functions": {
            "copy": {"parameters": [["x", "Reply"]], "returns": "Reply",
                     "layouts": {"Reply": {"enum": ["Missing", "Found(Item)"]},
                                 "Item": {"record": ["count: u8", "active: bool"]}},
                     "requires": [], "ensures": ["(result == x)"]}}}
        self.source.write_text(source)
        run(self.tool, "baseline", self.source, "--out", self.out, check=True)
        self.assertEqual(json.loads(self.out.read_text()), expected)
        reviewed = self.work / "review.json"
        reviewed.write_text(json.dumps(expected, sort_keys=True))
        self.trusted.write_text(source)
        edit = source.replace("{ x }", "{ match x { Found(i) => Found(i), Missing => Missing } }")
        for path in (reviewed, self.trusted):
            original = path.read_bytes()
            for candidate in (source, edit, source.replace("count: u8", "count: uint8")):
                self.source.write_text(candidate)
                run(self.tool, "prove", self.source, "--baseline", path, check=True)
            for candidate in (
                source.replace("result == x", "true"),
                source.replace("count: u8", "count: u16"),
                source.replace("Missing, Found(Item)", "Found(Item), Missing"),
                source.replace("count: u8, active: bool", "active: bool, count: u8"),
            ):
                self.source.write_text(candidate)
                result = run(self.tool, "prove", self.source, "--baseline", path, "--json",
                             env=dict(os.environ, GILT_Z3="/missing"))
                self.assertEqual(result.returncode, 1, result)
                self.assertEqual(json.loads(result.stdout)["status"], "failed")
                if path == reviewed and "count: u16" in candidate:
                    issue = json.loads(result.stdout)["diagnostics"][0]
                    self.assertEqual(candidate[issue["start"]:issue["end"]], "count: u16")
            self.assertEqual(path.read_bytes(), original)
        faulty = source.replace("{ x }", "{ Missing }")
        self.source.write_text(faulty)
        result = run(self.tool, "prove", self.source, "--baseline", reviewed, "--json")
        self.assertEqual(result.returncode, 1, result)
        self.assertEqual(json.loads(result.stdout)["status"], "failed")
        self.assertEqual(json.loads(result.stdout)["functions"][0]["status"], "failed")
        self.source.write_text(source.replace("== Missing", "!= Missing"))
        result = run(self.tool, "prove", self.source, "--baseline", self.trusted)
        self.assertEqual(result.returncode, 1, result)
        self.assertIn("contract or test changed", result.stderr)
        self.source.write_text(source)
        missing = dict(os.environ, GILT_Z3="/missing")
        unavailable = run(self.tool, "baseline", self.source, "--out", self.work / "missing.json", env=missing)
        self.assertNotEqual(unavailable.returncode, 0)
        self.assertFalse((self.work / "missing.json").exists())
        for candidate in (faulty, source.replace("== Missing", "!= Missing"),
                          source.replace("ensures", "requires false; ensures")):
            self.source.write_text(candidate)
            output = self.work / "invalid.json"
            result = run(self.tool, "baseline", self.source, "--out", output)
            self.assertEqual(result.returncode, 1, result)
            self.assertFalse(output.exists())

    def test_proof_outcomes(self):
        reviewed = "fn same(x:u8)->u8 ensures result == x; {x}"
        self.trusted.write_text(reviewed)
        faulty = reviewed.replace("{x}", "{if x==255 {0} else {x}}")
        for candidate, status in ((faulty, "failed"), (reviewed, "passed"), (faulty, "failed")):
            self.source.write_text(candidate)
            for mode in ("exhaustive", "inline", "modular"):
                with self.subTest(mode=mode, status=status):
                    args = ["check", self.source] if mode == "exhaustive" else [
                        "prove", self.source, "--baseline", self.trusted]
                    if mode == "modular":
                        args.append("--modular")
                    result = run(self.tool, *args, "--json")
                    self.assertEqual(result.returncode, 0 if status == "passed" else 1)
                    report = json.loads(result.stdout)
                    self.assertEqual(report["status"], status)
                    if mode == "exhaustive":
                        self.assertEqual(report["evidence_kind"], "exhaustive-verification")
                        function, = report["functions"]
                        self.assertEqual((function["admitted_inputs"], function["total_inputs"]), (256, 256))
                    else:
                        self.assertEqual(report["proof_mode"], mode)
                    if status == "failed":
                        issue, = report["diagnostics"]
                        self.assertEqual(candidate[issue["start"]:issue["end"]], "result == x")
                        self.assertEqual(issue["counterexample"], {"x": 255 if mode == "exhaustive" else "255"})
        self.source.write_text(faulty.replace("ensures", "requires x<255; ensures"))
        restricted = json.loads(run(self.tool, "check", self.source, "--json", check=True).stdout)
        function, = restricted["functions"]
        self.assertEqual((function["admitted_inputs"], function["total_inputs"]), (255, 256))
        for flags in ([], ["--modular"]):
            rejected = run(self.tool, "prove", self.source, "--baseline", self.trusted, *flags, "--json")
            self.assertEqual(rejected.returncode, 1)
            self.assertEqual(json.loads(rejected.stdout)["diagnostics"][0]["expression"], "x<255")
        self.assertEqual(self.trusted.read_text(), reviewed)

    def test_named_model_must_replay(self):
        self.source.write_text("enum Flag { Off, On }\nfn same(x:Flag)->Flag ensures result==x; {x}")
        solver = self.work / "solver"
        solver.write_text('#!/bin/sh\nif [ "$1" = -version ]; then echo "Z3 version fixture"; exit; fi\n'
                          'printf "sat\\nsat\\n"\n'
                          'if grep -q get-value; then echo "((x0 $VALUE))"; fi\n')
        solver.chmod(0o700)
        for value in ("100000000000000000001", "100000000000000000003", "0"):
            result = run(self.tool, "prove", self.source, "--json",
                         env=dict(os.environ, GILT_Z3=str(solver), VALUE=value))
            self.assertEqual(result.returncode, 2, result)
            report = json.loads(result.stdout)
            self.assertEqual(report["status"], "incomplete")
            self.assertNotIn("counterexample", report["diagnostics"][0])

    def test_named_unsupported_proofs(self):
        self.source.write_text("enum Flag { Off, On }\nfn same(x:Flag)->Flag ensures result==x; {x}")
        solver = self.work / "solver"
        solver.write_text("#!/bin/sh\ncat >/dev/null\necho unknown\n")
        solver.chmod(0o700)
        refused = run(self.tool, "prove", self.source, "--modular", "--json",
                      env=dict(os.environ, GILT_Z3=str(solver)))
        self.assertEqual(refused.returncode, 2, refused)
        self.assertEqual(json.loads(refused.stdout)["status"], "incomplete")
        self.assertIn("unknown", refused.stdout)

    def test_named_modular_contracts(self):
        helper = "fn helper(x:Flag)->Flag ensures result==x; {x}"
        source = ("enum Flag { Off, On }\nfn same(x:Flag)->Flag ensures result==x; {helper(x)}\n" + helper)
        for tool in self.review_compilers():
            for body, error in ((helper, None), (helper.replace("ensures result==x; ", ""), "contract-insufficient"),
                                (helper.replace("{x}", "{Off}"), "postcondition")):
                self.source.write_text(source.replace(helper, body))
                with self.subTest(tool=tool, error=error):
                    result = run(tool, "prove", self.source, "--modular", "--json")
                    self.assertEqual(result.returncode, int(bool(error)), result)
                    report = json.loads(result.stdout)
                    self.assertEqual(report["proof_mode"], "modular")
                    self.assertEqual(report["status"], "failed" if error else "passed")
                    if error:
                        issue = next(d for d in report["diagnostics"]
                                     if d.get("code") == "contract-insufficient" or "counterexample" in d)
                        self.assertEqual(issue["code"], error)
                        if error == "postcondition":
                            self.assertEqual(self.source.read_text()[issue["start"]:issue["end"]], "result==x")
                            self.assertEqual(issue["counterexample"], {"x": {"case": "On", "payload": None}})
            run(tool, "prove", ROOT / "examples/inventory-adjust.gilt", "--modular", check=True)

    def test_modular_blocked_callers(self):
        source = ("enum Flag { Off, On }\n"
                  "fn top(x:Flag)->Flag {middle(x)}\n"
                  "fn middle(x:Flag)->Flag {helper(x)}\n"
                  "fn helper(x:Flag)->Flag ensures result==x; {Off}\n"
                  "fn other(x:Flag)->Flag {x}")
        self.source.write_text(source)
        for tool in self.review_compilers():
            with self.subTest(tool=tool):
                args = (tool, "prove", self.source, "--modular")
                result = run(*args, "--json")
                self.assertEqual(result.returncode, 1, result)
                report = json.loads(result.stdout)
                self.assertEqual(report["status"], "failed")
                fault, middle, top = report["diagnostics"]
                self.assertEqual(fault["code"], "postcondition")
                self.assertEqual(fault["counterexample"], {"x": {"case": "On", "payload": None}})
                self.assertEqual({f["name"]: f["status"] for f in report["functions"]},
                                 {"helper": "failed", "middle": "blocked", "top": "blocked", "other": "verified"})
                for function in report["functions"]:
                    if function["status"] == "blocked":
                        self.assertEqual(function["non_vacuity"], "not-run")
                        self.assertEqual(function["counterexample_query"], "not-run")
                        self.assertFalse(function["counterexample_replayed"])
                human = run(*args)
                self.assertEqual(human.returncode, 1, human)
                output = human.stdout + human.stderr
                for issue, name, body in ((middle, "middle", "helper(x)"), (top, "top", "middle(x)")):
                    self.assertEqual(issue["code"], "dependency-unverified")
                    self.assertEqual(issue["message"], f"`{name}` depends on a function whose proof did not pass")
                    self.assertEqual(source[issue["start"]:issue["end"]], body)
                    self.assertNotIn("counterexample", issue)
                    self.assertIn(f"{name}: blocked", output)
                    self.assertIn("error[dependency-unverified]: " + issue["message"], output)

    def test_scalar_modular_blocked_callers(self):
        source = ("fn caller(x:u8)->u8 requires x==1; {bad(x)+0}\n"
                  "fn bad(x:u8)->u8 requires x==1; ensures result==x; {0}\n"
                  "fn independent()->u8 {1}")
        self.source.write_text(source)
        for tool in self.review_compilers():
            with self.subTest(tool=tool):
                result = run(tool, "prove", self.source, "--modular", "--json")
                self.assertEqual(result.returncode, 1, result)
                report = json.loads(result.stdout)
                self.assertEqual(report["status"], "failed")
                fault, blocked = report["diagnostics"]
                self.assertEqual(source[fault["start"]:fault["end"]], "result==x")
                self.assertEqual(int(fault["counterexample"]["x"]), 1)
                self.assertEqual(blocked["code"], "dependency-unverified")
                self.assertEqual(source[blocked["start"]:blocked["end"]], "bad(x)+0")
                self.assertNotIn("counterexample", blocked)
                self.assertEqual({f["name"]: f["status"] for f in report["functions"]},
                                 {"bad": "failed", "caller": "blocked", "independent": "verified"})

    def test_modular_unverified_dependencies(self):
        solver = self.work / "solver"
        solver.write_text('#!/bin/sh\nif [ "$1" = -version ]; then echo "Z3 version fixture"; exit; fi\n'
                          'cat >/dev/null\necho unknown\n')
        solver.chmod(0o700)
        for tool in self.review_compilers():
            for prefix, ty in (("", "bool"), ("enum Flag { Off, On }\n", "Flag")):
                for reason in ("unknown", "contract-insufficient", "vacuous-contract"):
                    with self.subTest(tool=tool, ty=ty, reason=reason):
                        contract = "requires false;" if reason == "vacuous-contract" else ""
                        body = "weak(x)" if reason == "contract-insufficient" else "x"
                        source = (prefix + f"fn caller(x:{ty})->{ty} {{helper(x)}}\n"
                                  f"fn helper(x:{ty})->{ty} {contract} ensures result==x; {{{body}}}")
                        if reason == "contract-insufficient":
                            source += f"\nfn weak(x:{ty})->{ty} {{x}}"
                        self.source.write_text(source)
                        unknown = reason == "unknown"
                        env = dict(os.environ, GILT_Z3=str(solver)) if unknown else os.environ
                        result = run(tool, "prove", self.source, "--modular", "--json", env=env)
                        incomplete = unknown and tool == self.tool
                        self.assertEqual(result.returncode, 2 if incomplete else 1, result)
                        report = json.loads(result.stdout)
                        self.assertEqual(report["status"], "incomplete" if incomplete else "failed")
                        statuses = {f["name"]: f["status"] for f in report["functions"]}
                        self.assertEqual(statuses["caller"], "blocked")
                        self.assertEqual(statuses["helper"], "failed" if reason == "vacuous-contract" else "inconclusive")
                        fault, blocked = report["diagnostics"]
                        if unknown:
                            self.assertIn("unknown", fault["message"])
                        else:
                            self.assertEqual(fault["code"], reason)
                        self.assertEqual(blocked["code"], "dependency-unverified")
                        self.assertEqual(source[blocked["start"]:blocked["end"]], "helper(x)")
                        self.assertNotIn("counterexample", fault)
                        self.assertNotIn("counterexample", blocked)

    def test_named_modular_witnesses(self):
        nested = ("enum Flag { Off, On } record Box { f: Flag, n: u8 } enum State { Empty, Full(Box) } "
                  "fn same(x:State)->State requires x == Full(Box { f: On, n: 9 }); ensures result==x; {Empty}")
        payload = {"record": "Box", "fields": {"f": {"case": "On", "payload": None}, "n": 9}}
        overflow = "record Box { n: u8 } fn inc(x:Box,y:u8)->u8 requires y==1; {x.n+y}"
        for tool in self.review_compilers():
            for source, code, expression, witness in (
                (nested, "postcondition", "result==x", {"x": {"case": "Full", "payload": payload}}),
                (overflow, "arithmetic", "x.n+y", {"x": {"record": "Box", "fields": {"n": 255}}, "y": 1}),
            ):
                with self.subTest(tool=tool, code=code):
                    self.source.write_text(source)
                    result = run(tool, "prove", self.source, "--modular", "--json")
                    self.assertEqual(result.returncode, 1, result)
                    report = json.loads(result.stdout)
                    self.assertEqual((report["proof_mode"], report["status"]), ("modular", "failed"))
                    issue, = report["diagnostics"]
                    self.assertEqual(issue["code"], code)
                    self.assertEqual(source[issue["start"]:issue["end"]], expression)
                    self.assertEqual(issue["counterexample"], witness)

    def test_named_modular_admission(self):
        source = "enum Flag { Off, On } fn same(x:Flag)->Flag requires false; {x}"
        self.source.write_text(source)
        for tool in self.review_compilers():
            with self.subTest(tool=tool):
                result = run(tool, "prove", self.source, "--modular", "--json")
                self.assertEqual(result.returncode, 1, result)
                report = json.loads(result.stdout)
                self.assertEqual((report["proof_mode"], report["status"]), ("modular", "failed"))
                issue, = report["diagnostics"]
                self.assertEqual(issue["code"], "vacuous-contract")
                self.assertEqual(source[issue["start"]:issue["end"]], "x")
                self.assertNotIn("counterexample", issue)

    def test_named_modular_model_must_replay(self):
        self.source.write_text("enum Flag { Off, On } fn same(x:Flag)->Flag ensures result==x; {Off}")
        solver = self.work / "solver"
        solver.write_text('#!/bin/sh\nif [ "$1" = -version ]; then echo "Z3 version fixture"; exit; fi\n'
                          'echo sat\nif grep -q get-value; then echo "((x0 $VALUE))"; fi\n')
        solver.chmod(0o700)
        for value, status in (("100000000000000000002", "failed"), ("100000000000000000001", "incomplete")):
            result = run(self.tool, "prove", self.source, "--modular", "--json",
                         env=dict(os.environ, GILT_Z3=str(solver), VALUE=value))
            report = json.loads(result.stdout)
            self.assertEqual(report["status"], status, result)
            issue, = report["diagnostics"]
            if status == "failed":
                self.assertEqual(issue["code"], "postcondition")
                self.assertEqual(issue["counterexample"], {"x": {"case": "On", "payload": None}})
            else:
                self.assertEqual(result.returncode, 2, result)
                self.assertIn("could not confirm counterexample", issue["message"])
                self.assertNotIn("counterexample", issue)

    def test_named_exhaustive_inputs(self):
        with patch.object(sys, "path", [str(ROOT / "scripts"), *sys.path]):
            import check_reference

        for name, steps in check_reference.named_checks():
            for tool in self.review_compilers():
                with self.subTest(name=name, tool=tool):
                    step, = steps
                    self.source.write_text(step.files["input.gilt"])
                    result = run(tool, *step.command.split(), cwd=self.work)
                    self.assertEqual(result.returncode, step.code, result)
                    self.assertEqual(json.loads(result.stdout), step.stdout)
        for tool in self.review_compilers():
            result = run(tool, "test", ROOT / "examples/inventory-error.gilt", "--json", check=True)
            report = json.loads(result.stdout)
            self.assertEqual(report["tests_passed"], 2)
            self.assertEqual([(f["name"], f["admitted_inputs"], f["total_inputs"]) for f in report["functions"]],
                             [("code", 513, 513), ("report", 513, 513)])

    def test_named_exhaustive_callee_precondition(self):
        source = ("enum Flag { Off, On }\n"
                  "fn helper(x:Flag)->Flag requires x==Off; {x}\n"
                  "fn caller(x:Flag)->Flag {helper(x)}\n"
                  "fn nested(y:Flag)->Flag {caller(y)}\n"
                  "test excluded { helper(On)==Off }\n")
        self.source.write_text(source)
        message = "call to `helper` violates its precondition"
        call = source.index("helper(x)")
        example = source.index("helper(On)")
        for tool in self.review_compilers():
            with self.subTest(tool=tool):
                result = run(tool, "test", self.source, "--json")
                self.assertEqual(result.returncode, 1, result)
                report = json.loads(result.stdout)
                self.assertEqual(report["status"], "failed")
                self.assertEqual(report["functions"], [
                    {"name": name, "status": status, "total_inputs": 2, "admitted_inputs": count}
                    for name, status, count in (("helper", "verified", 1), ("caller", "failed", 2),
                                                ("nested", "failed", 2))])
                self.assertEqual(report["diagnostics"], [
                    {"code": "precondition", "message": message,
                     "start": call, "end": call + len("helper(x)"),
                     "counterexample": {param: {"case": "On", "payload": None}}}
                    for param in ("x", "y")
                ] + [{"code": "precondition", "message": "test `excluded`: " + message,
                      "start": example, "end": example + len("helper(On)")}])

    def test_inventory_review(self):
        source = ROOT / "examples/inventory-adjust.gilt"
        baseline = source.with_suffix(".contracts.json")
        original = baseline.read_bytes()
        result = run(self.tool, "prove", source, "--baseline", baseline, "--json", check=True)
        report = json.loads(result.stdout)
        self.assertEqual(report["solver_checks"], 6)
        self.assertEqual(report["baseline_sha256"], hashlib.sha256(original).hexdigest())
        self.assertEqual(baseline.read_bytes(), original)

    def test_named_review_distinguishes_integer_aliases(self):
        source = "record u16 { x: uint16 }\nfn same(a: u16) -> u16 ensures result == a; { a }\n"
        self.source.write_text(source)
        path = self.work / "review.json"
        run(self.tool, "baseline", self.source, "--out", path, check=True)
        snapshot = json.loads(path.read_text())
        self.assertEqual(snapshot["functions"]["same"]["layouts"], {"u16": {"record": ["x: uint16"]}})
        self.assertIs(snapshot.pop("distinct_integer_types"), True)
        run(self.tool, "prove", self.source, "--baseline", path, check=True)
        old = self.work / "ambiguous.json"
        old.write_text(json.dumps(snapshot))
        self.assertEqual(run(self.tool, "prove", self.source, "--baseline", old).returncode, 1)

    def test_named_snapshot_requires_complete_proof(self):
        self.source.write_text("enum Flag { Off, On }\nfn same(x: Flag) -> Flag ensures result == x; { x }\n")
        solver = self.work / "solver"
        solver.write_text('#!/bin/sh\nif [ "$1" = -version ]; then echo "Z3 version fixture"; exit; fi\n'
                          'cat >/dev/null\nprintf "sat\\nunknown\\n"\n')
        solver.chmod(0o700)
        env = dict(os.environ, GILT_Z3=str(solver))
        result = run(self.tool, "prove", self.source, "--json", env=env)
        self.assertEqual(result.returncode, 2, result)
        self.assertEqual(json.loads(result.stdout)["status"], "incomplete")
        result = run(self.tool, "baseline", self.source, "--out", self.out, env=env)
        self.assertEqual(result.returncode, 2, result)
        self.assertFalse(self.out.exists())

    def test_nested_review_covers_payloads(self):
        source = """record Item { count: u8 }
enum Failure { Missing, Full(Item) }
record Reply { outcome: Option<Result<Item, Failure>> }
fn copy(r: Reply) -> Reply ensures result == r; {
    Reply { outcome: match r.outcome {
        None => None, Some(x) => Some(match x {
            Ok(i) => Ok(i), Err(e) => Err(match e {
                Full(old) => Full(old), Missing => Missing
            })
        })
    } }
}
test empty { copy(Reply { outcome: None }).outcome == None }
"""
        self.trusted.write_text(source)
        for text, status in ((source, 0), (source.replace("=> Full(old)", "=> Missing"), 1)):
            self.source.write_text(text)
            run(self.tool, "samples", self.source, check=True)
            result = run(self.tool, "prove", self.source, "--baseline", self.trusted, "--json")
            self.assertEqual(result.returncode, status, result)
            report = json.loads(result.stdout)
            self.assertEqual(report["functions"][0]["counterexample_query"], "sat" if status else "unsat")
            self.assertEqual(report["functions"][0]["counterexample_replayed"], bool(status))
            if status:
                issue = report["diagnostics"][0]
                self.assertEqual(issue["expression"], "result == r")
                self.assertRegex(issue["counterexample"]["r"],
                                 r"^Reply\{outcome:Some\(Err\(Full\(Item\{count:\d+\}\)\)\)\}$")

    def test_named_project_review(self):
        run(self.tool, "init", cwd=self.work, check=True)
        path = self.work / "src/main.gilt"
        trusted = self.work / "expected.gilt"
        trusted.write_text("test reviewed { code(Found(Item { count: 7 })) == 7 }\n")
        source = """record Item { count: u8 }
enum Reply { Missing, Found(Item) }
fn code(x: Reply) -> u8 ensures x != Missing || result == 0;
{ match x { Missing => 0, Found(i) => i.count } }
test local { code(Found(Item { count: 7 })) == 7 }
"""
        contracts = self.work / "contracts.json"
        contracts.write_text(json.dumps({"src/main.gilt": {
            "schema_version": 1, "semantics": "proof-pure-unsigned-v2", "functions": {
                "code": {"parameters": [["x", "Reply"]], "returns": "u8",
                         "layouts": {"Reply": {"enum": ["Missing", "Found(Item)"]},
                                     "Item": {"record": ["count: u8"]}},
                         "requires": [], "ensures": ["((x != Missing) || (result == 0))"]}}}}))
        original = contracts.read_bytes(), trusted.read_bytes()
        for text, status in ((source, 0), (source.replace("=> i.count", "=> 8").replace("== 7", "== 8"), 1)):
            path.write_text(text)
            run(self.tool, "fmt", path, check=True)
            result = run(self.tool, "verify", "--json", cwd=self.work)
            self.assertEqual(result.returncode, status, result)
            rows = json.loads(result.stdout)["results"]
            self.assertIn({"phase": "proof", "id": "src/main.gilt", "status": "passed"}, rows)
            example = next(r for r in rows if r["phase"] == "trusted-example")
            self.assertEqual(example["id"], "src/main.gilt::reviewed")
            self.assertEqual(example["status"], "failed" if status else "passed")
            self.assertEqual((contracts.read_bytes(), trusted.read_bytes()), original)
        path.write_text(source.replace("Missing => 0", "Missing => 1"))
        run(self.tool, "fmt", path, check=True)
        result = run(self.tool, "verify", "--json", cwd=self.work)
        self.assertEqual(result.returncode, 1, result)
        self.assertIn({"phase": "proof", "id": "src/main.gilt", "status": "failed"},
                      json.loads(result.stdout)["results"])
        issue, = [r["diagnostic"] for r in json.loads(result.stdout)["results"] if "diagnostic" in r]
        self.assertEqual(issue["counterexample"], {"x": "Missing"})
        self.assertEqual(issue["expression"], "(x != Missing) || (result == 0)")

    def test_named_counterexample(self):
        reviewed = """record Item { count: u64, active: bool }
enum Reply { Missing, Found(Item) }
fn identity(x: u8) -> u8 ensures result == x; { x }
fn copy(r: Reply, n: i8) -> Reply
    requires n == -128;
    requires r == Found(Item { count: 18446744073709551615, active: true });
    ensures result == r;
{ r }
"""
        self.trusted.write_text(reviewed)
        self.source.write_text(reviewed.replace("{ r }", "{ Missing }"))
        args = (self.tool, "prove", self.source, "--baseline", self.trusted)
        failed = run(*args, "--json")
        self.assertEqual(failed.returncode, 1, failed)
        report = json.loads(failed.stdout)
        self.assertEqual(report["proof_mode"], "inline")
        self.assertEqual([f["counterexample_replayed"] for f in report["functions"]], [False, True])
        issue, = report["diagnostics"]
        self.assertEqual(issue["expression"], "result == r")
        expected = "Found(Item{count:18446744073709551615,active:true})"
        self.assertEqual(issue["counterexample"], {"r": expected, "n": "-128"})
        human = run(*args)
        self.assertIn(f"r={expected} n=-128", human.stderr)
        self.assertNotIn("((x0 ", human.stderr)
        self.source.write_text(reviewed)
        run(*args, check=True)

    def test_enum_round_trip(self):
        source = (ROOT / "examples/inventory-error.gilt").read_text()
        self.source.write_text(" ".join(source.split()))
        for flags in ((), ("--check",)):
            result = run(self.tool, "samples", self.source, check=True)
            self.assertEqual(result.stdout, "examples passed: 2\n")
            run(self.tool, "fmt", self.source, *flags, check=True)
            self.assertEqual(self.source.read_text(), source)
        self.source.write_text(source.replace("Overflow(n) => 2", "Overflow(n) => 1"))
        failed = run(self.tool, "samples", self.source)
        self.assertEqual(failed.returncode, 1, failed)
        self.assertIn("test distinguish failed", failed.stderr)

    def test_enum_project(self):
        run(self.tool, "init", cwd=self.work, check=True)
        trusted = self.work / "expected.gilt"
        trusted.write_text("test expected { code(Overflow(7)) == 2 }\n")
        original = trusted.read_bytes()
        source = (ROOT / "examples/inventory-error.gilt").read_text()
        faulty = source.replace("Overflow(n) => 2", "Overflow(n) => 1").replace("== 2)", "== 1)")
        for text, status in ((source, 0), (faulty, 1)):
            (self.work / "src/main.gilt").write_text(text)
            run(self.tool, "check", "--json", cwd=self.work, check=True)
            result = run(self.tool, "test", "--jsonl", cwd=self.work)
            self.assertEqual(result.returncode, status, result)
            rows = [json.loads(line) for line in result.stdout.splitlines()]
            self.assertEqual(rows[-1]["exit"], status)
            self.assertIn("src/main.gilt::expected", result.stdout)
            self.assertEqual(trusted.read_bytes(), original)

    def test_enum_layouts(self):
        source = """record Reply { outcome: Option<Result<Item, Failure>> }
enum Failure { Missing, Full(Item) }
record Item { count: uint16 }
enum Spare { Full(bool) }
fn wrap(x: Result<Item, Failure>) -> Reply { Reply { outcome: Some(x) } }
fn count(r: Reply) -> u16 {
    match r.outcome { None => 0, Some(x) => match x {
        Err(e) => match e { Full(old) => old.count, Missing => 1 / 0 },
        Ok(item) => item.count } }
}
test found { count(wrap(Ok(Item { count: 65535 }))) == 65535 }
test full { count(wrap(Err(Full(Item { count: 500 })))) == 500 }
test same { wrap(Err(Missing)).outcome == Some(Err(Missing)) }
test distinct { wrap(Err(Missing)).outcome != None }
"""
        self.source.write_text(source)
        stage = self.tool.parent
        events = self.work / "events"
        tokens = self.work / "tokens"
        for flags in ((), ("--check",)):
            events.write_text(run(stage / "scan", self.source, "0", "0", check=True).stdout)
            tokens.write_text(run(stage / "project", "tokens", self.source, events, check=True).stdout)
            result = run(stage / "named", tokens, events, "contracts", "0", "0", check=True)
            wrap = json.loads(result.stdout)["functions"]["wrap"]
            self.assertEqual(wrap["parameters"], [["x", "Result<Item, Failure>"]])
            self.assertEqual(wrap["layouts"], {
                "Reply": {"record": ["outcome: Option<Result<Item, Failure>>"]},
                "Option<Result<Item, Failure>>": {"enum": ["None", "Some(Result<Item, Failure>)"]},
                "Result<Item, Failure>": {"enum": ["Ok(Item)", "Err(Failure)"]},
                "Failure": {"enum": ["Missing", "Full(Item)"]},
                "Item": {"record": ["count: u16"]}})
            self.assertEqual(run(self.tool, "samples", self.source, check=True).stdout, "examples passed: 4\n")
            run(self.tool, "fmt", self.source, *flags, check=True)
        self.source.write_text(source.replace("Full(old) => old.count", "Full(old) => 1 / 0"))
        failed = run(self.tool, "samples", self.source)
        self.assertEqual(failed.returncode, 1, failed)
        self.assertIn("test full failed", failed.stderr)

    def test_enum_diagnostics(self):
        prefix = "enum E { Empty, Value(u8) } fn read(x: E) -> u8 { 0 } fn use(x: E) -> u8 { "
        for expression, span, message in (
                ("match x { Empty => 0 }", "x", "non-exhaustive match for E: missing `Value`"),
                ("match x { Empty => 0, Empty => 1 }", "Empty", "duplicate arm `Empty`"),
                ("match x { Empty => 0, Other => 1 }", "Other", "impossible arm `Other`"),
                ("match x { Empty(n) => 0, Value(n) => n }", "Empty", "takes no payload"),
                ("match x { Empty => 0, Value => 1 }", "Value", "requires a payload binding"),
                ("match x { Empty => 0, Value(x) => 1 }", "1", "requires a fresh name"),
                ("match x { Empty => 0, Value(_) => 1 }", "1", "requires a fresh name"),
                ("match true { Empty => 0 }", "true", "match requires an enum"),
                ("match x { Empty => 0, Value(n) => true }", "true", "incompatible"),
                ("read(Value(false))", "false", "expected `u8` payload for `Value`"),
                ("read(Value(256))", "256", "out of range"),
                ("read(Empty(1))", "Empty(1)", "takes no payload"),
                ("read(Value)", "Value", "requires a payload")):
            with self.subTest(expression=expression):
                source = prefix + expression + " }"
                self.source.write_text(source)
                result = run(self.tool, "samples", self.source)
                self.assertEqual(result.returncode, 2, result)
                start = source.rindex(span)
                self.assertIn(f"at bytes {start}..{start+len(span)}: {span}", result.stderr)
                self.assertIn(message, result.stderr)
                self.assertNotEqual(run(self.tool, "fmt", self.source).returncode, 0)
                self.assertEqual(self.source.read_text(), source)

    def test_enum_scope(self):
        source = """enum A { Empty, Value(i8) }
enum B { Empty, Value(i8) }
enum Box { Wrapped(A) }
fn unwrap(x: Box) -> A { match x { Wrapped(a) => a } }
fn other(x: B) -> B { x }
fn delta(x: A) -> i8 { match x { Empty => 0, Value(n) => n } }
test minimum { delta(unwrap(Wrapped(Value(-128)))) == -128 }
test signed { unwrap(Wrapped(Value(-1))) != Value(1) }
test separate { other(Empty) == Empty }
"""
        self.source.write_text(source)
        self.assertEqual(run(self.tool, "samples", self.source, check=True).stdout, "examples passed: 3\n")
        for invalid in (
                source.replace("Empty => 0", "Empty => n"),
                source.replace("Value(n) => n", "Value(n) => match x { Empty => 0, Value(n) => n }"),
                source.replace("other(Empty) == Empty", "other(Empty) == unwrap(Wrapped(Empty))"),
                source.replace("Wrapped(Value(-128))", "Wrapped(other(Value(-128)))"),
                "enum Void {}", "enum Repeat { X, X }", "enum Loop { Next(Option<Loop>) }"):
            self.source.write_text(invalid)
            self.assertEqual(run(self.tool, "samples", self.source).returncode, 2, invalid)

    def test_record_examples(self):
        source = (ROOT / "examples/inventory_item.gilt").read_text()
        self.source.write_text(source)
        result = run(self.tool, "samples", self.source)
        self.assertEqual((result.returncode, result.stdout), (0, "examples passed: 1\n"), result)
        self.source.write_text(source.replace("item.count + 1", "item.count + 2"))
        failed = run(self.tool, "samples", self.source)
        self.assertEqual(failed.returncode, 1, failed)
        self.assertIn("test inventory failed", failed.stderr)

    def test_record_round_trip(self):
        for example, passed in (("inventory_item", 1), ("transfer_result", 6)):
            expected = (ROOT / f"examples/{example}.gilt").read_text()
            self.source.write_text(" ".join(expected.split()))
            for step in ((), ("--check",)):
                result = run(self.tool, "samples", self.source, check=True)
                self.assertEqual(result.stdout, f"examples passed: {passed}\n")
                run(self.tool, "fmt", self.source, *step, check=True)
                self.assertEqual(self.source.read_text(), expected)

    def test_record_layouts(self):
        source = """record Parcel { item: Item, live: bool }
record Item { sku: u64, count: byte }
record Spare { count: u8 }
fn unwrap(x: Parcel) -> Item ensures result.count == x.item.count; { x.item }
fn flag(x: bool) -> bool { x }
test nested { unwrap(Parcel { live: true, item: Item { count: 4, sku: 500 } }) ==
              Item { sku: 500, count: 4 } && Item { count: 4, sku: 500 } != Item { count: 5, sku: 500 } }
"""
        self.source.write_text(source)
        stage = self.tool.parent
        events = self.work / "events"
        tokens = self.work / "tokens"
        events.write_text(run(stage / "scan", self.source, "0", "0", check=True).stdout)
        tokens.write_text(run(stage / "project", "tokens", self.source, events, check=True).stdout)
        result = run(stage / "named", tokens, events, "contracts", "0", "0", check=True)
        self.assertEqual(json.loads(result.stdout), {
            "schema_version": 1, "semantics": "proof-pure-unsigned-v2",
            "functions": {
                "unwrap": {"parameters": [["x", "Parcel"]], "returns": "Item",
                           "layouts": {"Item": {"record": ["sku: u64", "count: u8"]},
                                       "Parcel": {"record": ["item: Item", "live: bool"]}},
                           "requires": [], "ensures": ["(result.count == x.item.count)"]},
                "flag": {"parameters": [["x", "bool"]], "returns": "bool",
                         "requires": [], "ensures": []}}})
        self.assertEqual(run(self.tool, "samples", self.source, check=True).stdout, "examples passed: 1\n")
        run(self.tool, "fmt", self.source, check=True)
        self.assertIn("count: u8,", self.source.read_text())
        self.assertEqual(run(self.tool, "samples", self.source, check=True).stdout, "examples passed: 1\n")

    def test_record_diagnostics(self):
        declarations = """record Item { count: u8, valid: bool }
record Order { count: u8, valid: bool }
fn read(x: Item) -> u8 { x.count }
fn make(item: Item, order: Order) -> Item """
        missing = "Item { count: 1 }"
        for body, span, message in (
                (missing, missing, "missing field"),
                ("Item { count: 1, count: 2, valid: true }", "count", "duplicate field"),
                ("Item { value: 1, ..item }", "value", "unknown field"),
                ("Item { count: item.other, ..item }", "other", "unknown field"),
                ("Item { count: 256, ..item }", "256", "out of range"),
                ("Item { count: order.valid, ..item }", "order.valid", "incompatible"),
                ("Item { count: read(order), ..item }", "order", "incompatible"),
                ("Item { ..order }", "order", "incompatible"),
                ("order", "order", "incompatible")):
            with self.subTest(body=body):
                source = declarations + "{ " + body + " }"
                self.source.write_text(source)
                result = run(self.tool, "samples", self.source)
                self.assertNotEqual(result.returncode, 0)
                start = source.rindex(span)
                self.assertIn(f"at bytes {start}..{start+len(span)}: {span}", result.stderr)
                self.assertIn(message, result.stderr)
        for source in ("record Item { count: bool, count: u8 }",
                       "record Item { x: bool } record Item { x: u8 }",
                       "record Box { inner: Item } record Item { outer: Box }",
                       "record Box { x: Missing }",
                       declarations + "{ Item { ..item, count: 7 } }",
                       declarations + "{ if item == order { item } else { item } }"):
            self.source.write_text(source)
            self.assertNotEqual(run(self.tool, "samples", self.source).returncode, 0, source)
            self.assertNotEqual(run(self.tool, "fmt", self.source).returncode, 0, source)
            self.assertEqual(self.source.read_text(), source)

    def test_record_project(self):
        run(self.tool, "init", cwd=self.work, check=True)
        source = (ROOT / "examples/inventory_item.gilt").read_text()
        trusted = self.work / "expected.gilt"
        trusted.write_text("test zero { restock(Item { sku: 500, count: 0 }).count == 1 }\n")
        original = trusted.read_bytes()
        for text, success in ((source, True), (source.replace("item.count", "item.missing"), False)):
            (self.work / "src/main.gilt").write_text(text)
            for command in ("check", "test"):
                result = run(self.tool, command, "--jsonl", cwd=self.work)
                rows = [json.loads(line) for line in result.stdout.splitlines()]
                self.assertEqual(result.returncode == 0, success, result)
                self.assertEqual(rows[-1]["exit"], result.returncode)
                if success and command == "test":
                    self.assertIn("src/main.gilt::inventory", result.stdout)
                    self.assertIn("src/main.gilt::zero", result.stdout)
        faulty = source.replace("item.count + 1", "item.count + 2").replace("== 6", "== 7")
        (self.work / "src/main.gilt").write_text(faulty)
        result = run(self.tool, "test", "--jsonl", cwd=self.work)
        self.assertEqual(result.returncode, 1, result)
        self.assertIn("src/main.gilt::zero", result.stdout)
        self.assertEqual(trusted.read_bytes(), original)

    def test_record_boundaries(self):
        declarations = """record Reading { delta: i8, count: u8 }
fn adjust(x: Reading) -> Reading
    requires x.count < 255;
    ensures result.count == x.count + 1;
{ Reading { count: x.count + 1, ..x } }
"""
        passing = """test edge {
    (if true { adjust(Reading { delta: -128, count: 254 }) }
     else { adjust(Reading { delta: 0, count: 255 }) }).count == 255
}"""
        self.source.write_text(declarations + passing)
        run(self.tool, "fmt", self.source, check=True)
        run(self.tool, "fmt", self.source, "--check", check=True)
        self.assertEqual(run(self.tool, "samples", self.source, check=True).stdout, "examples passed: 1\n")
        for faulty in (passing.replace("if true", "if false"), passing.replace("-128", "-129"),
                       passing.replace("254", "255"), passing.replace("254", "256")):
            self.source.write_text(declarations + faulty)
            self.assertNotEqual(run(self.tool, "samples", self.source).returncode, 0)
        for depth in (128, 129):
            self.source.write_text("record R0 { v: bool }\n" + "".join(
                f"record R{i} {{ v: R{i-1} }}\n" for i in range(1, depth)))
            result = run(self.tool, "samples", self.source)
            self.assertEqual(result.returncode == 0, depth == 128, result)

    @classmethod
    def setUpClass(cls):
        if MISSING and os.environ.get("GILT_REQUIRE_WASM") == "1":
            raise RuntimeError("required Wasm tools missing: " + ", ".join(MISSING))
        tmp = tempfile.TemporaryDirectory()
        cls.addClassCleanup(tmp.cleanup)
        cls.root = Path(tmp.name)
        installed = cls.root / "installed"
        first = cls.root / "first"
        if "GILT_PREVIOUS_COMPILER" in os.environ:
            compiler = Path(os.environ["GILT_PREVIOUS_COMPILER"]).resolve(strict=True)
            run(ROOT / "bootstrap/gilt", "bootstrap", compiler, first, cwd=cls.root, check=True)
        else:
            run(ROOT / "bootstrap/gilt", "bootstrap", first, cwd=cls.root, check=True)
        check_stage(first)
        run(first / "gilt-driver", "rebuild", installed, cwd=cls.root, check=True)
        check_stage(installed)
        cls.tool = installed.rename(cls.root / "second") / "gilt-driver"

    @unittest.skipUnless(platform.system() == "Linux" and platform.machine() == "x86_64",
                         "requires Linux x86-64")
    def test_packet_reader_reports_the_original_budget_range(self):
        packet = (ROOT / "examples/packet_reuse.gilt").read_text()
        text = "// café 📦\n" + packet
        start = text.encode().index(b"budget")
        source = self.source
        source.write_text(text)
        for backend in ("direct", "c"):
            with self.subTest(backend=backend):
                result = run(self.tool, "runtime", source, "--backend", backend, "--out", self.out)
                self.assertEqual(result.returncode, 2, result)
                self.assertIn(f"{source}: unsupported token at bytes {start}..{start+6}: budget",
                              result.stderr)
                self.assertFalse(self.out.exists())

    @unittest.skipUnless(platform.system() == "Linux" and platform.machine() == "x86_64",
                         "requires Linux x86-64")
    def test_direct_large_image(self):
        self.check_large_image(self.tool, self.direct_env())

    def check_large_image(self, tool, env):
        self.source.write_text("program { let a[1]; let x = arg(1); if x {"
                               + "x=x+1;" * 8500
                               + "} a[0]=x; if a[0]==8501 {print(73);} else {print(a[0]);} }")
        out = self.work / "large-image"
        run("/bin/sh", "-c", 'ulimit -s 512 && exec "$@"', "sh",
            tool, "runtime", self.source, "--backend", "direct", "--out", out,
            env=env, check=True)
        program = out / "program"
        self.assertGreater(program.stat().st_size, 2 * 65536 + 1024)
        for value, expected in [(0, 0), (1, 73), (2, 8502)]:
            self.assertEqual(run(program, str(value), check=True).stdout, f"{expected}\n")
        self.source.write_text('program {write("' + "a" * 65535 + '");}')
        rejected = self.work / "oversized-instruction"
        result = run(tool, "runtime", self.source, "--backend", "direct", "--out", rejected, env=env)
        self.assertEqual(result.returncode, 2, result.stderr)
        self.assertIn("instruction storage exhausted", result.stderr)
        self.assertFalse(rejected.exists())
        reviewed = "fn choose(x:bool)->u8 ensures result==if x {73} else {42}; {if x {73} else {42}}"
        self.trusted.write_text(reviewed)
        self.source.write_text(reviewed.replace("{if x", "{if " + "!" * 16400 + "x"))
        out = self.work / "large-policy"
        run(tool, "build", self.source, "--baseline", self.trusted, "--backend", "direct",
            "--out", out, env=env, check=True)
        self.assertGreater((out / "program").stat().st_size, 2 * 65536 + 1024)
        self.assertEqual(run(out / "program", input="0 0\n0 1\n", check=True).stdout, "42\n73\n")
        self.source.write_text(reviewed.replace("{if x", "{if " + "!" * 16401 + "x"))
        rejected = self.work / "wrong-branch"
        result = run(tool, "build", self.source, "--baseline", self.trusted, "--backend", "direct",
                     "--out", rejected, env=env)
        self.assertEqual(result.returncode, 1, result.stderr)
        self.assertIn("counterexample: choose", result.stderr)
        self.assertFalse(rejected.exists())
        self.assertEqual(self.trusted.read_text(), reviewed)

    @unittest.skipUnless(platform.system() == "Linux" and platform.machine() == "x86_64",
                         "requires Linux x86-64")
    def test_direct_image_offsets(self):
        stage = self.work / "stage"
        shutil.copytree(self.tool.parent, stage, symlinks=True)
        self.source.write_text("program {print(73);}")
        env = self.direct_env()
        for words in ["200 268435456 0", "200 0 1 207 268435456", "200 0 1 34 65536",
                      "200 0 1 34 0", "200 0 2 12 73"]:
            with self.subTest(words=words):
                (stage / "lower").write_text(f"#!/bin/sh\nprintf '%s\\n' {words} .\n")
                result = run(stage / "gilt-driver", "runtime", self.source, "--backend", "direct",
                             "--out", self.out, env=env)
                self.assertEqual(result.returncode, 2, result.stderr)
                self.assertIn("cannot emit runtime program", result.stderr)
                self.assertFalse(self.out.exists())

    @unittest.skipUnless(platform.system() == "Linux" and platform.machine() == "x86_64",
                         "requires Linux x86-64")
    def test_direct_image_write_failure(self):
        self.check_image_write_failure(self.tool, self.direct_env())

    def check_image_write_failure(self, tool, env):
        stage = self.work / "limited"
        shutil.copytree(tool.parent, stage, symlinks=True)
        (stage / "elf").rename(stage / "emitter")
        (stage / "elf").write_text('#!/bin/sh\nulimit -f 1 || exit 1\nexec "${0%/*}/emitter" "$@"\n')
        (stage / "elf").chmod(0o700)
        self.source.write_text("program { let x=0;" + "x=x+1;" * 4200 + "print(x); }")
        result = run(stage / "gilt-driver", "runtime", self.source, "--backend", "direct",
                     "--out", self.work / "interrupted", env=env)
        self.assertEqual(result.returncode, 2, result.stderr)
        self.assertIn("cannot emit runtime program", result.stderr)
        self.assertFalse((self.work / "interrupted").exists())

    @unittest.skipUnless(platform.system() == "Linux" and platform.machine() == "x86_64",
                         "requires Linux x86-64")
    def test_direct_bootstrap_compiler(self):
        env = {"PATH": ""}
        source = self.tool.parent / "compiler.gilt"
        build = (self.tool, "runtime", source, "--backend", "direct", "--out", self.out)
        built = run(*build, env=env, check=True)
        self.assertEqual((built.stdout, built.stderr), ("", ""))
        self.assertEqual(json.loads((self.out / "build.json").read_text())["artifacts"][0]["backend"], "direct")
        compiler = self.out / "program"
        for name, mode, expected in [(source, "c", "compiler.in"),
                                     (source.with_name("scan.gilt"), "scanner", "scan.in")]:
            result = subprocess.check_output([compiler, name, mode], env=env, timeout=10)
            self.assertEqual(result, (ROOT / "bootstrap" / expected).read_bytes())
        self.source.write_text("program { let x = x; }")
        self.assertEqual(run(compiler, self.source, "c", env=env).returncode, 2)
        command = [self.tool, "runtime", self.source, "--backend", "direct", "--out", self.work / "other"]
        self.assertEqual(run(*command, env=env).returncode, 2)
        self.assertFalse((self.work / "other").exists())
        self.source.write_text("program { let x = 1; print(x); unsupported(x); }")
        failed = run(*command, env=env)
        self.assertEqual(failed.returncode, 2)
        self.assertIn(f"{self.source}: unsupported token at bytes 31..42: unsupported", failed.stderr)
        self.assertFalse((self.work / "other").exists())
        self.source.write_text("""program {
            let a[2];
            a[1] = arg(1);
            assert(a[1] == 0 || 12 / a[1] == 3);
            emit(65 + a[1]);
            print(a[1] % 3);
        }""")
        run(*command, env=env, check=True)
        other = self.work / "other/program"
        self.assertEqual(run(other, "0", env=env, check=True).stdout, "A0\n")
        self.assertEqual(run(other, "4", env=env, check=True).stdout, "E1\n")
        self.assertEqual(run(other, "5", env=env).returncode, 2)

    @unittest.skipUnless(platform.system() == "Linux" and platform.machine() == "x86_64",
                         "requires Linux x86-64")
    def test_direct_stage(self):
        tools = self.work / "bin"
        tools.mkdir()
        (tools / "z3").symlink_to(shutil.which(os.environ.get("GILT_Z3", "z3")))
        env = {"PATH": str(tools), "TMPDIR": str(self.work)}
        installed = self.work / "original"

        def rebuild(driver, output):
            built = run(driver, "rebuild", output, "--backend", "direct",
                        cwd=self.work, env=env, check=True)
            check_stage(output)
            self.assertEqual((built.stdout, built.stderr), ("passed: 16 solver checks\n", ""))

        rebuild(self.tool, installed)
        moved = installed.rename(self.work / "moved stage")
        second = self.work / "second"
        for stage, output in [(moved, self.out), (self.out, second)]:
            rebuild(stage / "gilt-driver", output)
            self.assertEqual(moved.lstat().st_mode, output.lstat().st_mode)
            self.assertEqual({p.name for p in moved.iterdir()}, {p.name for p in output.iterdir()})
            for path in moved.iterdir():
                other = output / path.name
                self.assertFalse(other.is_symlink(), other)
                self.assertEqual(path.lstat().st_mode, other.lstat().st_mode, other)
                self.assertTrue(path.read_bytes() == other.read_bytes(), other)
            self.check_scanner_rules(output)
        self.check_imperative_driver(second / "gilt-driver")
        for stage in (moved, self.out, second):
            for name, count in (("inventory_item", 1), ("inventory-error", 2)):
                example = ROOT / f"examples/{name}.gilt"
                run(stage / "gilt-driver", "fmt", example, "--check", env=env, check=True)
                result = run(stage / "gilt-driver", "samples", example, env=env, check=True)
                self.assertEqual(result.stdout, f"examples passed: {count}\n")
        for name in "scan rules tables compiler pure named lower elf baseline samples project response report projects imperative preview editor rebuild modular driver".split():
            binary = (self.out / name).read_bytes()
            self.assertEqual(binary[:4], b"\x7fELF")
            self.assertNotEqual(binary, (self.tool.parent / name).read_bytes(), name)
        for name in "compiler scan byte_classes operator_pairs precedence".split():
            with self.subTest(stale=name):
                artifact = f"{name}.in"
                trusted = (ROOT / "bootstrap" / artifact).read_bytes()
                self.assertEqual((second / artifact).read_bytes(), trusted)
                stale = shutil.copytree(second, self.work / f"stale-{name}")
                (stale / artifact).write_bytes(trusted + b"\n")
                output = self.work / f"rejected-{name}"
                result = run(stale / "gilt-driver", "rebuild", output, "--backend", "direct",
                             cwd=self.work, env=env)
                self.assertEqual(result.returncode, 2, result.stderr)
                self.assertIn(f"stale {artifact}", result.stderr)
                self.assertFalse(output.exists())
        faulty = shutil.copytree(second, self.work / "faulty")
        lexer = faulty / "lexer.gilt"
        lexer.write_text(lexer.read_text().replace("byte < 58", "byte < 57"))
        rejected = self.work / "bad-rule"
        result = run(faulty / "gilt-driver", "rebuild", rejected, "--backend", "direct",
                     cwd=self.work, env=env)
        self.assertEqual(result.returncode, 2, result.stderr)
        self.assertIn("scanner rule enumeration failed: failed ", result.stderr)
        self.assertIn(" 57 256 0", result.stderr)
        self.assertFalse(rejected.exists())
        app = self.work / "next"
        transfer = ROOT / "examples/transfer.gilt"
        self.source.write_bytes(transfer.read_bytes())
        examples = run(second / "gilt-driver", "samples", self.source, cwd=self.work, env=env, check=True)
        self.assertIn("examples passed: 7", examples.stdout)
        reviewed = self.work / "transfer.contracts.json"
        original = transfer.with_suffix(".contracts.json").read_bytes()
        reviewed.write_bytes(original)
        command = [second / "gilt-driver", "build", self.source, "--baseline", reviewed,
                   "--backend", "direct", "--out", self.work / "transfer"]
        run(*command, cwd=self.work, env=env, check=True)
        inputs, answers = self.transfer_cases()
        executed = run(self.work / "transfer/program", input=inputs, cwd=self.work, env=env, check=True)
        self.assertEqual(executed.stdout, answers)
        self.assertEqual(reviewed.read_bytes(), original)
        report = json.loads((self.work / "transfer/build.json").read_bytes())
        self.assertEqual(report["baseline_sha256"], hashlib.sha256(original).hexdigest())
        self.source.write_text(transfer.read_text().replace("    ensures (result <= sender);", ""))
        failed = run(*command[:-1], self.work / "changed", env=env)
        self.assertEqual(failed.returncode, 1, failed.stderr)
        self.assertIn("contract changed", failed.stderr)
        self.assertFalse((self.work / "changed").exists())
        self.assertEqual(reviewed.read_bytes(), original)
        self.trusted.write_text("fn high(x:u64)->bool ensures result==(x>4294967296); {x>4294967296}")
        self.source.write_bytes(self.trusted.read_bytes())
        scalar = self.work / "scalar"
        run(second / "gilt-driver", "build", self.source, "--baseline", self.trusted,
            "--backend", "direct", "--out", scalar, env=env, check=True)
        records = f"0 4294967296\n0 4294967297\n0 {MAX}\n"
        self.assertEqual(run(scalar / "program", input=records, env=env, check=True).stdout,
                         "0\n1\n1\n")
        run(second / "gilt-driver", "runtime", second / "pure.gilt", "--backend", "direct",
            "--out", app, env=env, check=True)
        self.assertEqual((app / "program").read_bytes(), (self.out / "pure").read_bytes())
        self.source.write_text(" " * 65536 + "program { print(73); }")
        runtime = self.work / "large"
        run(second / "gilt-driver", "runtime", self.source, "--backend", "direct",
            "--out", runtime, env=env, check=True)
        self.assertEqual(run(runtime / "program", env=env, check=True).stdout, "73\n")
        self.source.write_text("//" + "a"*131072 + "\nfn f(x:u8)->u8 {x} test large { f(1)==1 }")
        result = run(second / "gilt-driver", "samples", self.source, env=env, check=True)
        self.assertIn("examples passed: 1", result.stdout)
        self.source.write_text("program { let x=0;" + " " * 65536 + "x=}")
        rejected = self.work / "rejected"
        result = run(self.out / "gilt-driver", "runtime", self.source, "--backend", "direct",
                     "--out", rejected, env=env)
        self.assertEqual(result.returncode, 2, result.stderr)
        self.assertIn("invalid or unsupported runtime program", result.stderr)
        self.assertFalse(rejected.exists())
        self.check_large_image(second / "gilt-driver", env)
        self.check_image_write_failure(second / "gilt-driver", env)
        self.check_large_source(second / "gilt-driver", env)
        self.check_large_contract_map(second / "gilt-driver", env)
        self.check_expression_capacity(second / "gilt-driver", env)
        self.check_sample_storage(second / "gilt-driver", env)
        self.check_runtime_storage(second / "gilt-driver", env)
        demo = self.work / "demo"
        demo.mkdir()
        (demo / transfer.name).write_bytes(transfer.read_bytes())
        (demo / "review.json").write_text(json.dumps({transfer.name: json.loads(original)}))
        (demo / "gilt.json").write_text(json.dumps({
            "edition": 1, "sources": [transfer.name],
            "verify": {"contracts": "review.json", "proof": "required"}}))
        verified = run(second / "gilt-driver", "verify", "--json", cwd=demo, env=env, check=True)
        rows = json.loads(verified.stdout)["results"]
        self.assertEqual([r["count"] for r in rows if r["phase"] == "test"], [7])
        self.assertEqual(sum(r["status"] == "verified" for r in rows), 4)
        nested = self.project_fixture()
        checked = run(second / "gilt-driver", "check", "--json", cwd=nested, env=env)
        self.assertEqual(checked.returncode, 1, checked.stderr)
        self.assertEqual([row["id"] for row in json.loads(checked.stdout)["results"]
                          if row["phase"] == "types"], ["src/helper.gilt", "src/sub/main.gilt"])
        (nested / "main.gilt").write_text("test one { true }")
        helper = nested.parent / "helper.gilt"
        helper.write_text("fn missing(x:u8)->u8 { x } test copy { missing(3)==3 }")
        trusted = self.work / "tests"
        trusted.write_text("test copy { missing(3)==3 }")
        command = [second / "gilt-driver", "test", "--jsonl"]
        run(*command, cwd=nested, env=env, check=True)
        trusted.write_text("")
        result = run(*command, cwd=nested, env=env)
        self.assertEqual(result.returncode, 2)
        events = [json.loads(row) for row in result.stdout.splitlines()]
        self.assertEqual(events[0]["result"], {"phase": "test", "id": "src/helper.gilt::copy", "status": "passed"})
        self.assertEqual((events[-1]["event"], events[-1]["status"]), ("summary", "invalid"))

    @unittest.skipUnless(platform.system() == "Linux" and platform.machine() == "x86_64",
                         "requires Linux x86-64")
    def test_installed_direct_transfer(self):
        installed = self.root / "direct"
        run(self.tool, "rebuild", installed, "--backend", "direct", cwd=self.root, check=True)
        check_stage(installed)
        stage = shutil.copytree(installed, self.work / "moved stage", symlinks=True,
                                ignore=shutil.ignore_patterns("*.gilt", "*.proof", "*.in"))
        shutil.rmtree(installed)
        tools = self.work / "destination tools"
        tools.mkdir()
        (tools / "z3").symlink_to(shutil.which(os.environ.get("GILT_Z3", "z3")))
        context = dict(cwd=self.work, env={"PATH": tools.name, "TMPDIR": str(self.work)})
        driver = stage / "gilt-driver"
        source = self.work / "transfer.gilt"
        reviewed = self.work / "transfer.contracts.json"
        for path in (source, reviewed):
            shutil.copyfile(ROOT / "examples" / path.name, path)
        args = (source, "--baseline", reviewed)
        proof = run(driver, "prove", *args, **context, check=True)
        self.assertIn("passed: 15 solver checks", proof.stdout)
        structured = run(driver, "prove", *args, "--json", **context, check=True)
        report = json.loads(structured.stdout)
        self.assertEqual((report["status"], report["solver_checks"], report["diagnostics"]),
                         ("passed", 15, []))
        self.assertEqual(report["tests_passed"], 7)
        samples = run(driver, "samples", source, **context, check=True)
        self.assertIn("examples passed: 7", samples.stdout)
        build = (driver, "build", *args, "--backend", "direct", "--out")
        missing = run(*build, self.out, cwd=self.work, env={"PATH": ""})
        self.assertEqual(missing.returncode, 2, missing)
        self.assertIn("missing Z3", missing.stderr)
        self.assertFalse(self.out.exists())
        self.assertFalse(any(path.is_symlink() and path.readlink().is_absolute()
                             for path in stage.rglob("*")))
        unsupported = run(*build, self.out, "--require-translation-validation", **context)
        self.assertEqual(unsupported.returncode, 2)
        self.assertIn("GILT_TRANSLATION_CHECKER", unsupported.stderr)
        self.assertFalse(self.out.exists())
        run(*build, self.out, **context, check=True)
        report = json.loads((self.out / "build.json").read_bytes())
        for name, path in [("source", source), ("baseline", reviewed)]:
            self.assertEqual(report[f"{name}_sha256"], hashlib.sha256(path.read_bytes()).hexdigest())
        self.assertEqual(report["source_proof"]["status"], "passed")
        self.assertFalse(report["executables_validated"])
        artifact, = report["artifacts"]
        self.assertEqual((artifact["target"], artifact["backend"], artifact["abi"]),
                         ("native", "direct", "x86_64-linux"))
        self.assertEqual(artifact["startup"], "passed")
        self.assertEqual(artifact["execution"], "not-run")
        self.assertEqual(artifact["translation_validation"], "not-run")
        self.assertEqual(artifact["path"], "program")
        program = self.out / artifact["path"]
        checksum = f'{artifact["sha256"]}  {artifact["path"]}\n'
        consumer = (shutil.which("sha256sum"), "--check", "-")
        run(*consumer, input=checksum, cwd=self.out, env=context["env"], check=True)
        inputs, answers = self.transfer_cases()
        self.assertEqual(run(program, input=inputs, **context, check=True).stdout, answers)
        with program.open("ab") as file:
            file.write(b"\0")
        run(program, input="", **context, check=True)
        self.assertEqual(run(program, input=inputs, **context, check=True).stdout, answers)
        stale = run(*consumer, input=checksum, cwd=self.out, env=context["env"])
        self.assertEqual(stale.returncode, 1)
        self.assertEqual(json.loads((self.out / "build.json").read_bytes()), report)
        self.assertEqual(source.read_bytes(), (ROOT / "examples" / source.name).read_bytes())
        faulty = source.read_text().replace("{ (sender - amount) } else { sender }\n}",
                                            "{ sender } else { sender }\n}")
        source.write_text(faulty)
        rejected = self.work / "rejected"
        failed = run(*build, rejected, **context)
        self.assertEqual(failed.returncode, 1, failed.stderr)
        self.assertIn("counterexample: debit", failed.stderr)
        structured = run(*build, rejected, "--json", **context)
        self.assertEqual(structured.returncode, 1)
        errors = json.loads(structured.stdout)["source_proof"]["diagnostics"]
        self.assertEqual([e["function"] for e in errors],
                         ["debit", "transfer_laws", "permitted_transfer", "full_balance_transfer"])
        error = errors[0]
        self.assertEqual(error["source"], str(source))
        self.assertEqual(error["function"], "debit")
        contract = json.loads(reviewed.read_text())["functions"]["debit"]["ensures"][1]
        self.assertEqual(error["expression"], contract)
        self.assertEqual(faulty[error["start"]:error["end"]], contract)
        witness = error["counterexample"]
        self.assertEqual(witness["authorized"], "1")
        self.assertLessEqual(1, int(witness["amount"]))
        self.assertLessEqual(int(witness["amount"]), int(witness["sender"]))
        self.assertLessEqual(int(witness["amount"]), MAX - int(witness["recipient"]))
        self.assertNotIn(".gilt.", structured.stdout + structured.stderr)
        self.assertFalse(rejected.exists())
        self.assertEqual(reviewed.read_bytes(), (ROOT / "examples" / reviewed.name).read_bytes())

        source.write_text("fn bad(x:Option<u64>)->u64 { match x { Some(n)=>n+1, None=>0 } }")
        failed = run(driver, "prove", source, "--modular", "--json", **context)
        self.assertEqual(failed.returncode, 1)
        error, = json.loads(failed.stdout)["diagnostics"]
        self.assertEqual(error["counterexample"], {"x": f"1 {MAX}"})
        self.assertEqual(error["expression"], "match x { Some(n)=>n+1, None=>0 }")

        self.trusted.write_text("""
fn cap(n:u64,limit:u64)->u64 ensures result==if n<limit {n} else {limit};
{if n<limit {n} else {limit}}
fn remaining(limit:u64,used:u64)->u64 ensures result==if used<limit {limit-used} else {0};
{if used<limit {limit-used} else {0}}
test exhausted { remaining(5,6)==0 }
""")
        candidate = self.trusted.read_text().replace(
            "{if used<limit {limit-used} else {0}}", "{limit-cap(used,limit)}")
        self.assertNotEqual(candidate, self.trusted.read_text())
        self.source.write_text(candidate)
        run(driver, "samples", self.source, **context, check=True)
        quota = self.work / "quota"
        run(driver, "build", self.source, "--baseline", self.trusted,
            "--backend", "direct", "--out", quota, **context, check=True)
        records = f"0 {MAX} 7\n1 {MAX} 7\n1 7 7\n1 7 {MAX}\n"
        self.assertEqual(run(quota / "program", input=records, **context, check=True).stdout,
                         f"7\n{MAX-7}\n0\n0\n")

    def test_scanner_rules_without_compiler(self):
        self.check_scanner_rules(self.tool.parent)

    def test_rebuild_requires_renamed_scanner_input(self):
        stage = shutil.copytree(self.tool.parent, self.work / "stage")
        lexer = stage / "lexer.gilt"
        lexer.rename(lexer.with_suffix(".proof"))
        result = run(stage / "gilt-driver", "rebuild", self.out, "--backend", "direct",
                     cwd=self.work)
        self.assertEqual(result.returncode, 2, result)
        self.assertIn("lexer.gilt", result.stderr)
        self.assertFalse(self.out.exists())

    @unittest.skipUnless(platform.system() == "Linux" and platform.machine() == "x86_64",
                         "requires Linux x86-64")
    def test_driver_bootstrap(self):
        stage = shutil.copytree(self.tool.parent, self.work / "stage")
        check_stage(stage)
        (stage / "compiler").unlink()
        driver = stage / "gilt-driver"
        missing = run(driver, "bootstrap", "missing", self.out, cwd=self.work)
        self.assertEqual(missing.returncode, 2, missing)
        self.assertIn("missing", missing.stderr)
        self.assertFalse(self.out.exists())
        run(driver, "bootstrap", self.out, cwd=self.work, check=True)
        self.check_bootstrap_output()

    def check_bootstrap_output(self):
        check_stage(self.out)
        self.assertEqual((self.out / "compiler.in").read_bytes(), (ROOT / "bootstrap/compiler.in").read_bytes())
        run(self.out / "gilt-driver", "--help", env={"PATH": ""}, check=True)

    @unittest.skipUnless(os.environ.get("GILT_PREVIOUS_COMPILER"), "requires a previous installation")
    def test_driver_previous_compiler(self):
        previous = self.work / "previous compiler"
        shutil.copy(Path(os.environ["GILT_PREVIOUS_COMPILER"]).resolve(strict=True), previous)
        stage = shutil.copytree(self.tool.parent, self.work / "stage")
        check_stage(stage)
        (stage / "compiler").unlink()
        run(stage / "gilt-driver", "bootstrap", previous.name, self.out, cwd=self.work, check=True)
        self.check_bootstrap_output()

    def test_driver_interrupted_rebuild(self):
        compiler = self.work / "cc"
        compiler.write_text('#!/bin/sh\nkill -TERM "$PPID"\nexec /bin/sleep 30\n')
        compiler.chmod(0o700)
        result = run(self.tool, "rebuild", self.out, cwd=self.work, env=dict(os.environ, CC=str(compiler)))
        self.assertEqual(result.returncode, -signal.SIGTERM, result)
        self.assertFalse(self.out.exists())
        self.assertFalse(list(self.work.glob(".gilt.*")))

    def test_driver_rebuild_publication(self):
        parent = self.work / "nested stages"
        dest = parent / "next"
        args = (self.tool, "rebuild", dest.relative_to(self.work), "--backend", "direct")
        missing = run(*args, cwd=self.work)
        self.assertEqual(missing.returncode, 2, missing)
        self.assertFalse(parent.exists())
        parent.mkdir()
        dest.symlink_to("missing")
        refused = run(*args, cwd=self.work)
        self.assertEqual(refused.returncode, 2, refused)
        self.assertIn("output already exists", refused.stderr)
        self.assertEqual(dest.readlink(), Path("missing"))
        dest.unlink()
        solver = self.work / "solver"
        marker = self.work / "nested-proof"
        solver.write_text("""#!/bin/sh
if [ "$1" = -version ]; then
    test -x out/gilt-driver || exit 1
    pwd > "$MARKER"
    exit 1
fi
exit 1
""")
        solver.chmod(0o700)
        failed = run(*args, cwd=self.work, env=dict(os.environ, GILT_Z3=str(solver), MARKER=str(marker)))
        self.assertEqual(failed.returncode, 2, failed)
        self.assertEqual(Path(marker.read_text().strip()).parent, parent)
        self.assertIn("./out/gilt-driver prove", failed.stderr)
        self.assertFalse(list(parent.iterdir()))
        solver.write_text("""#!/bin/sh
if [ "$1" = -version ]; then
    mkdir "$DEST" || exit 1
    echo previous > "$DEST/marker"
fi
exec "$REAL_SOLVER" "$@"
""")
        env = dict(os.environ, GILT_Z3=str(solver), DEST=str(dest),
                   REAL_SOLVER=shutil.which(os.environ.get("GILT_Z3", "z3")))
        lost = run(*args, cwd=self.work, env=env)
        self.assertEqual(lost.returncode, 2, lost)
        self.assertIn("output already exists", lost.stderr)
        self.assertEqual(list(parent.iterdir()), [dest])
        self.assertEqual(list(dest.iterdir()), [dest / "marker"])
        self.assertEqual((dest / "marker").read_text(), "previous\n")

    def test_driver_missing_siblings(self):
        stage = shutil.copytree(self.tool.parent, self.work / "stage")
        decoy = self.work / "gilt"
        marker = self.work / "called"
        decoy.write_text('#!/bin/sh\necho called > "$MARKER"\nexit 1\n')
        decoy.chmod(0o700)
        env = dict(PATH=str(self.work), MARKER=str(marker), TMPDIR=str(self.work))
        for name in ("gcc", "as", "ld"):
            (self.work / name).symlink_to(shutil.which(name))
        self.source.write_text("test one { true }")
        for name, args in [("driver", ("--help",)), ("scan", ("samples", self.source)),
                           ("compiler", ("rebuild", self.out)), ("lower", ("rebuild", self.out, "--backend", "direct"))]:
            with self.subTest(name=name):
                sibling = stage / name
                saved = sibling.rename(self.work / "removed")
                failed = run(stage / "gilt-driver", *args, cwd=self.work, env=env)
                saved.rename(sibling)
                self.assertEqual(failed.returncode, 2, failed)
                self.assertIn(name, failed.stderr)
                self.assertFalse(marker.exists())
                self.assertFalse(self.out.exists())
                self.assertFalse(list(self.work.glob(".gilt.*")))

    def test_driver_failed_compiler_does_not_retry_seed(self):
        previous = self.work / "failed compiler"
        previous.write_text("#!/bin/sh\necho previous-failed >&2\nexit 42\n")
        previous.chmod(0o700)
        cc = self.work / "cc"
        cc.write_text('#!/bin/sh\ncase " $* " in *" out/compiler.in "*) echo seed-attempted >&2; exit 42;; esac\n'
                      'exec "$REAL_CC" "$@"\n')
        cc.chmod(0o700)
        env = dict(os.environ, CC=str(cc), REAL_CC=os.environ.get("CC", "gcc"))
        failed = run(self.tool, "bootstrap", previous.name, self.out,
                     cwd=self.work, env=env)
        self.assertEqual(failed.returncode, 2, failed)
        self.assertIn("previous-failed", failed.stderr)
        self.assertIn(str(previous), failed.stderr)
        self.assertNotIn("seed-attempted", failed.stderr)
        self.assertFalse(self.out.exists())
        self.assertFalse(list(self.work.glob(".gilt.*")))

    @unittest.skipUnless(platform.system() == "Linux" and platform.machine() == "x86_64",
                         "requires Linux x86-64")
    def test_driver_rebuild(self):
        tools = self.work / "tools"
        tools.mkdir()
        for name in ("gcc", "as", "ld", "sed"):
            (tools / name).symlink_to(shutil.which(name))
        (tools / "z3").symlink_to(shutil.which(os.environ.get("GILT_Z3", "z3")))
        env = dict(PATH=str(tools), TMPDIR=str(self.work))
        for backend in ("direct", "c"):
            with self.subTest(backend=backend):
                env["CC"] = str(self.work / "absent") if backend == "direct" else os.environ.get("CC", "gcc")
                previous = shutil.copytree(self.tool.parent, self.work / backend)
                modes = {p.name: p.lstat().st_mode for p in previous.iterdir()}
                first = self.work / f"{backend} first"
                second = self.work / f"{backend} second"
                for stage, dest in ((previous, first), (first, second)):
                    output = dest.relative_to(self.work) if stage == previous else dest
                    result = run(stage / "gilt-driver", "rebuild", output, "--backend", backend,
                                 cwd=self.work, env=env, umask=0, check=True)
                    self.assertIn("passed: 16 solver checks", result.stdout)
                    check_stage(dest)
                    self.assertEqual(dest.stat().st_mode, previous.stat().st_mode, dest)
                    self.assertEqual({p.name: p.lstat().st_mode for p in dest.iterdir()}, modes)
                    for artifact in (ROOT / "bootstrap").glob("*.in"):
                        self.assertEqual((dest / artifact.name).read_bytes(), artifact.read_bytes())
                for path in first.iterdir():
                    other = second / path.name
                    self.assertTrue(path.read_bytes() == other.read_bytes(), other)
                driver = previous / "gilt-driver"
                missing = run(driver, "rebuild", self.out, cwd=self.work,
                              env=dict(env, CC=str(self.work / "absent-cc")))
                self.assertEqual(missing.returncode, 2, missing)
                self.assertIn("absent-cc", missing.stderr)
                self.assertFalse(self.out.exists())
                table = previous / "byte_classes.in"
                table.write_bytes(table.read_bytes() + b"\n")
                before = {p.name: p.read_bytes() for p in previous.iterdir()}
                rejected = run(driver, "rebuild", self.out, "--backend", backend,
                               cwd=self.work, env=env)
                self.assertEqual(rejected.returncode, 2, rejected)
                self.assertIn("gilt: stale byte_classes.in", rejected.stderr)
                self.assertFalse(self.out.exists())
                self.assertFalse(list(self.work.glob(".gilt.*")))
                existing = run(driver, "rebuild", previous, cwd=self.work, env=env)
                self.assertEqual(existing.returncode, 2, existing)
                self.assertIn("output already exists", existing.stderr)
                self.assertEqual(before, {p.name: p.read_bytes() for p in previous.iterdir()})
                shutil.rmtree(previous)
                shutil.rmtree(first)
                moved = second.rename(self.work / f"{backend} moved")
                self.check_scanner_rules(moved)
                shutil.copyfile(ROOT / "examples/transfer.gilt", self.source)
                samples = run(moved / "gilt-driver", "samples", self.source,
                              cwd=self.work, env=env, check=True)
                self.assertIn("examples passed: 7", samples.stdout)
                self.check_driver_streams(moved / "gilt-driver", env)

    def check_driver_streams(self, driver, env):
        project = driver.parent.with_name(driver.parent.name + " project")
        run(driver, "init", project, env=env, check=True)
        for command, edition, stream in itertools.product(
            ("check", "verify"), ((), ("--edition", "1")), ("--json", "--jsonl"),
        ):
            args = (command, *edition, stream)
            result = run(driver, *args, cwd=project, env=env, check=True)
            self.assertEqual(result.stderr, "")
            if stream == "--jsonl":
                events = [json.loads(line) for line in result.stdout.splitlines()]
                summary = events.pop()
                rows = [event["result"] for event in events]
            else:
                summary = json.loads(result.stdout)
                rows = summary.pop("results")
            self.assertEqual(summary, {"schema_version": 2, "command": command, "event": "summary",
                                       "status": "passed", "exit": 0, "rerun": ["gilt", *args]})
            self.assertIn("src/main.gilt", [row["id"] for row in rows])
        project = project / "selection"
        tests = project / "tests"
        tests.mkdir(parents=True)
        (project / "gilt.json").write_text(json.dumps({
            "edition": 1, "sources": ["tests"],
            "verify": {"proof": "required", "contracts": "contracts.json"},
        }))
        (tests / "a.gilt").write_text("test one { true }")
        second = tests / "b.gilt"
        second.write_text("test two { false }")
        one, two = "tests/a.gilt::one", "tests/b.gilt::two"
        context = {"cwd": project, "env": {"PATH": ""}}
        failed = run(driver, "test", "--jsonl", **context)
        self.assertEqual(failed.returncode, 1, failed)
        events = [json.loads(line) for line in failed.stdout.splitlines()]
        self.assertEqual(events[-1]["event"], "summary")
        self.assertEqual(events[-1]["exit"], 1)
        self.assertEqual(json.loads((project / ".gilt/failed.json").read_text()), [two])
        second.write_text("test two { true }")
        for edition, selector, listing, output, stream in itertools.product(
            ((), ("--edition", "1")), ((), ("--filter", "one"), ("--exact", one), ("--failed",)),
            ((), ("--list",)), ((), ("--show-output",)), ((), ("--json",), ("--jsonl",)),
        ):
            args = ("test", *edition, *selector, *listing, *output, *stream)
            with self.subTest(stage=driver, args=args):
                if selector == ("--failed",):
                    second.write_text("test two { false }")
                    self.assertEqual(run(driver, "test", **context).returncode, 1)
                    second.write_text("test two { true }")
                result = run(driver, *args, **context, check=True)
                self.assertEqual(result.stderr, "")
                ids = [two] if selector == ("--failed",) else [one] if selector else [one, two]
                status = "listed" if listing else "passed"
                detail = bool(output and not listing)
                count = f"{len(ids)} selected, {2-len(ids)} filtered out"
                if not stream:
                    rows = "".join(f"{status}  test  {name}\n" + "true\n" * detail for name in ids)
                    self.assertEqual(result.stdout, rows + f"counted  selection  test\n{count}\ntest: passed\n")
                    continue
                if stream == ("--jsonl",):
                    events = [json.loads(line) for line in result.stdout.splitlines()]
                    summary = events.pop()
                    self.assertEqual([e["event"] for e in events], ["result"] * (len(ids)+1))
                    rows = [e["result"] for e in events]
                else:
                    summary = json.loads(result.stdout)
                    rows = summary.pop("results")
                self.assertEqual(summary, {"schema_version": 2, "command": "test", "event": "summary",
                                           "status": "passed", "exit": 0, "rerun": ["gilt", *args]})
                self.assertEqual(rows.pop(), {"phase": "selection", "status": "counted", "id": "test",
                                              "selected": len(ids), "filtered": 2-len(ids), "detail": count})
                self.assertEqual(rows, [{"phase": "test", "id": name, "status": status,
                                         **({"detail": "true"} if detail else {})} for name in ids])

    def check_scanner_rules(self, stage):
        events = self.work / "events"

        def evaluate(source):
            self.source.write_text(source)
            env = {"PATH": str(self.work)}
            events.write_text(run(stage / "scan", self.source, "0", "0", env=env, check=True).stdout)
            return run(stage / "rules", self.source, events, env=env)

        files = ["lexer.gilt", "identifier.gilt", "operator.gilt", "precedence.gilt", "punctuation.gilt"]
        result = evaluate("\n".join((stage / name).read_text() for name in files))
        self.assertEqual(result.returncode, 0, result.stderr)
        values = [bytes([i]) for i in range(256)]
        starts = {x for x in values if x.isalpha() or x == b"_"}
        continues = starts | {x for x in values if x.isdigit()}
        expected = [x in b" \t\n\f\r" for x in values] + [x.isdigit() for x in values]
        expected.extend(x in group for group in (starts, continues) for x in values)
        expected.extend(0 if x not in starts else 1 + (y in continues) for y in values for x in values)
        operators = set(b"-> => == != <= >= && ||".split())
        expected.extend(x + y in operators for y in values for x in values)
        levels = [b"||", b"&&", b"== !=", b"< <= > >=", b"+ -", b"* / %"]
        precedence = {op.ljust(2, b"\0"): n for n, group in enumerate(levels, 1) for op in group.split()}
        expected.extend(precedence.get(x + y, 0) for y in values for x in values)
        expected.extend(1 if x in b"(){}:,;+-*/%<>!." else 2 if x == b"?" else 4 if x in b"[]=" else 0
                        for x in values)
        self.assertEqual(len(expected), 197888)
        self.assertEqual(list(map(int, result.stdout.splitlines())), expected)
        answers = self.work / "answers"
        answers.write_text("".join(f"{int(value)}\n" for value in expected))
        for mode, name in [("classes", "byte_classes"), ("operators", "operator_pairs"),
                           ("precedence", "precedence")]:
            generated = run(stage / "tables", answers, mode, env={"PATH": ""}, check=True)
            self.assertEqual(generated.stdout.encode(), (stage / f"{name}.in").read_bytes())
        faulty = evaluate("fn high(x:u8)->bool ensures result == (x >= 128); { x > 128 }")
        self.assertEqual(faulty.returncode, 2)
        self.assertEqual(faulty.stdout, "0\n" * 128 + "failed 28 48 128 256 0\n")

    def test_host_executable_is_the_default(self):
        self.source.write_text("fn identity(x:u8)->u8 ensures result==x; {x}")
        self.trusted.write_text("fn identity(x:u8)->u8 ensures result==x; {x}")
        for name, options in [("default", []), ("explicit", ["--target", "native", "--emit", "exe"])]:
            out = self.work / name
            run(self.tool, "build", self.source, "--baseline", self.trusted,
                *options, "--out", out, check=True)
            self.assertEqual(run(out / "program", input="0 42\n", check=True).stdout, "42\n")

    def direct_env(self):
        for tool in "dirname mktemp mkdir cp cmp timeout wc chmod mv rm uname cat sha256sum".split():
            (self.work / tool).symlink_to(shutil.which(tool))
        return dict(os.environ, PATH=str(self.work),
                    GILT_Z3=shutil.which(os.environ.get("GILT_Z3", "z3")))

    @unittest.skipUnless(platform.system() == "Linux" and platform.machine() == "x86_64",
                         "requires Linux x86-64")
    def test_direct_tail_calls(self):
        reviewed = """
        fn swap(a:u64,n:u64,b:u64)->u64
          ensures result==if n%2==0 {a} else {b};
          decreases n;
        { if n>0 {swap(b,prev(n),a)} else {a} }
        fn prev(n:u64)->u64 requires n>0; ensures result==n-1; {n-1}
        """
        self.trusted.write_text(reviewed)
        env = self.direct_env()
        self.source.write_text(reviewed.replace("swap(b,prev(n),a)", "swap(a,n,b)"))
        failed = self.build(("--backend", "direct"), env=env)
        self.assertNotEqual(failed.returncode, 0)
        self.assertIn("solver: sat", failed.stderr)
        self.assertIn("induction swap", failed.stderr)
        self.assertFalse(self.out.exists())
        self.source.write_text(reviewed)
        self.build(("--backend", "direct"), env=env, check=True)
        requests = "".join(f"0 {MAX} {n} 20\n" for n in (0, 1, 1000000, 1000001))
        result = run("sh", "-c", "ulimit -s 256 && exec ./program", cwd=self.out,
                     input=requests, check=True)
        self.assertEqual(result.stdout, f"{MAX}\n20\n{MAX}\n20\n")

    @unittest.skipUnless(platform.system() == "Linux" and platform.machine() == "x86_64",
                         "requires Linux x86-64")
    def test_runtime_instruction_opcodes(self):
        elf = self.tool.parent / "elf"
        words = self.work / "words"

        def emit(mode, *instructions):
            fields = [mode, 0, len(instructions) // 2, *instructions]
            words.write_text("\n".join(map(str, fields)) + "\n.\n")
            return subprocess.run([elf, "0", words], capture_output=True, timeout=10)

        for mode, opcode in itertools.product((200, 221), (18, 37, 108, 200, 221, 231, MAX)):
            with self.subTest(mode=mode, opcode=opcode):
                result = emit(mode, 12, 42, opcode, 0, 205, 0)
                self.assertGreater(result.returncode, 0)
                self.assertEqual(result.stdout, b"")

        program = self.work / "program"
        for mode in (200, 221):
            with self.subTest(mode=mode, opcode=230):
                result = emit(mode, 230, 0, 205, 0)
                self.assertEqual(result.returncode, 0, result.stderr)
                program.write_bytes(result.stdout)
                program.chmod(0o700)
                self.assertEqual(run(program, check=True).stdout, "1\n")
                self.assertEqual(run(program, "7", "8", check=True).stdout, "3\n")

        result = emit(221, 12, 0, 33, 1, 12, 99, 34, 2, 35, 1, 12, 42, 35, 2, 205, 0)
        self.assertEqual(result.returncode, 0, result.stderr)
        program.write_bytes(result.stdout)
        program.chmod(0o700)
        self.assertEqual(run(program, check=True).stdout, "42\n")

    @unittest.skipUnless(platform.system() == "Linux" and platform.machine() == "x86_64",
                         "requires Linux x86-64")
    def test_direct_runtime_decrease_guard(self):
        stage = self.tool.parent
        events = self.work / "events"
        program = self.work / "program"
        self.source.write_text("""
        fn step(n:u64,next:u64,again:bool)->u64 decreases n;
        { if again {step(next,n,false)} else {n} }
        """)
        events.write_text(run(stage / "scan", self.source, "0", "0", check=True).stdout)
        words = self.work / "words"
        text = self.work / "text"
        text.write_text(run(stage / "project", "tokens", self.source, events, check=True).stdout)
        words.write_text(run(stage / "pure", text, events, "direct", "0", "65536", check=True).stdout)
        program.write_bytes(subprocess.check_output([stage / "elf", "0", words], timeout=10))
        program.chmod(0o700)
        self.assertEqual(run(program, input=f"0 {MAX} 0 1\n", check=True).stdout, "0\n")
        for n, successor in [(7, 7), (0, MAX)]:
            trapped = run(program, input=f"0 {n} {successor} 1\n")
            self.assertEqual((trapped.returncode, trapped.stdout), (3, ""))

    @unittest.skipUnless(platform.system() == "Linux" and platform.machine() == "x86_64",
                         "requires Linux x86-64")
    def test_direct_results(self):
        reviewed = """
        fn choose(x:Result<u64,u8>,y:Result<u8,u64>)->Result<u64,u8> {
            match copy(x) {
                Err(e)=>Err(e),
                Ok(n)=>match flip(y) { Ok(m)=>Ok(m), Err(b)=>Ok(n) }
            }
        }
        fn copy(x:Result<u64,u8>)->Result<u64,u8>
          ensures match result {
              Ok(n)=>match x { Ok(v)=>n==v, Err(e)=>false },
              Err(b)=>match x { Ok(v)=>false, Err(e)=>b==e }
          };
        { match x { Ok(n)=>Ok(n), Err(b)=>Err(b) } }
        fn flip(y:Result<u8,u64>)->Result<u64,u8> {
            match y { Err(n)=>copy(Ok(n)), Ok(b)=>copy(Err(b)) }
        }
        """
        self.trusted.write_text(reviewed)
        env = self.direct_env()
        self.source.write_text(reviewed.replace("Ok(n)=>Ok(n)", "Ok(n)=>Ok(0)"))
        failed = self.build(("--backend", "direct"), env=env)
        self.assertIn("counterexample: copy", failed.stderr)
        self.assertFalse(self.out.exists())
        self.source.write_text(reviewed)
        self.build(("--backend", "direct"), env=env, check=True)
        app = self.out / "program"
        records = [("0 0 4294967297 0 9", "0 4294967297"),
                   (f"0 0 7 1 {MAX}", f"0 {MAX}"), ("0 1 255 1 9", "1 255")]
        for value in (0, 2**32, 2**63, MAX):
            records.extend([(f"1 0 {value}", f"0 {value}"), (f"2 1 {value}", f"0 {value}")])
        for byte in range(256):
            records.extend([(f"1 1 {byte}", f"1 {byte}"), (f"2 0 {byte}", f"1 {byte}")])
        result = run(app, input="".join(r + "\n" for r, _ in records), check=True)
        self.assertEqual(result.stdout, "".join(a + "\n" for _, a in records))
        for bad in ["1 2 0", "2 2 0", "1 1 256", "2 0 256", "0 1 0 0 256",
                    f"1 0 {MAX+1}", f"2 1 {MAX+1}", "1 0", "2 1"]:
            failed = run(app, input="1 0 7\n" + bad)
            self.assertEqual((failed.returncode, failed.stdout), (4, "0 7\n"), bad)
        self.assertEqual(self.trusted.read_text(), reviewed)

    @unittest.skipUnless(platform.system() == "Linux" and platform.machine() == "x86_64",
                         "requires Linux x86-64")
    def test_direct_options(self):
        reviewed = """
        fn relay(a:u8,x:Option<u64>,b:u8)->Option<u64>
          ensures match result { None=>match x { None=>true, Some(v)=>false },
                                 Some(n)=>match x { None=>false, Some(v)=>v==n } };
        { if a<b { copy(x) } else { x } }
        fn copy(x:Option<u64>)->Option<u64> { match x { Some(n)=>Some(n), None=>None } }
        fn byte(x:Option<u8>)->Option<u8> { x }
        fn flag(x:Option<bool>)->Option<bool> { x }
        fn read(x:Option<u64>)->u64 {
            match copy(x) { None=>7, Some(v)=>v }
        }
        fn wrap(x:u64)->Option<u64> { copy(Some(x)) }
        """
        self.trusted.write_text(reviewed)
        env = self.direct_env()
        self.source.write_text(reviewed.replace("Some(n)=>Some(n)", "Some(n)=>None"))
        failed = self.build(("--backend", "direct"), env=env)
        self.assertIn("counterexample: relay", failed.stderr)
        self.assertFalse(self.out.exists())
        self.source.write_text(reviewed)
        self.build(("--backend", "direct"), env=env, check=True)
        records = [("4 0 0\n", "7\n"), ("4 1 0\n", "0\n"),
                   (f"4 1 {MAX}\n", f"{MAX}\n"), (f"5 {MAX}\n", f"1 {MAX}\n")]
        for prefix, suffix, values in [
            ("0 1", " 2", [0, 2**63, MAX]), ("0 2", " 1", [0, MAX]),
            ("1", "", [0, MAX]), ("2", "", range(256)), ("3", "", range(2)),
        ]:
            for pair in ["0 0", *(f"1 {v}" for v in values)]:
                records.append((f"{prefix} {pair}{suffix}\n", pair + "\n"))
        app = self.out / "program"
        result = run(app, input="".join(r for r, _ in records), check=True)
        self.assertEqual(result.stdout, "".join(a for _, a in records))
        for bad in ["1 2 0", "1 -1 0", "1 x 0", "1 0", "1 1", "1 0 1",
                    f"1 1 {MAX+1}", "2 1 256", "3 1 2"]:
            failed = run(app, input="1 1 0\n" + bad)
            self.assertEqual((failed.returncode, failed.stdout), (4, "1 0\n"), bad)
        self.assertEqual(self.trusted.read_text(), reviewed)

    @unittest.skipUnless(platform.system() == "Linux" and platform.machine() == "x86_64",
                         "requires Linux x86-64")
    def test_direct_option_precondition(self):
        reviewed = """
        fn positive(x:Option<u64>)->Option<u64>
          requires match x { None=>true, Some(n)=>n>0 };
        { x }
        """
        self.trusted.write_text(reviewed)
        self.source.write_text(reviewed)
        env = self.direct_env()
        self.build(("--backend", "direct"), env=env, check=True)
        result = run(self.out / "program", input=f"0 0 0\n0 1 {MAX}\n0 1 0\n")
        self.assertEqual((result.returncode, result.stdout), (4, f"0 0\n1 {MAX}\n"))

    @unittest.skipUnless(platform.system() == "Linux" and platform.machine() == "x86_64",
                         "requires Linux x86-64")
    def test_direct_scalars(self):
        env = self.direct_env()
        wide = [0, 255, 256, 2**32 + 1, 2**63, MAX - 1, MAX]
        for arg, result, body, inputs, answer in [
            ("u64", "u64", "x", wide, int),
            ("u64", "u64", str(MAX), wide, lambda x: MAX),
            ("u8", "u64", "4294967297", range(256), lambda x: 2**32 + 1),
            ("bool", "bool", "x", [0, 1], bool),
            ("bool", "bool", "!x", [0, 1], lambda x: not x),
            ("bool", "u8", "255", [0, 1], lambda x: 255),
            ("u8", "bool", "x <= 127", range(256), lambda x: x <= 127),
            ("u64", "bool", "x < 256", wide, lambda x: x < 256),
            ("u64", "bool", "4294967297 >= x", wide, lambda x: 2**32 + 1 >= x),
            ("u64", "bool", "x > 9223372036854775808", wide, lambda x: x > 2**63),
            ("u64", "bool", "(x == 18446744073709551615) != false", wide, lambda x: x == MAX),
            ("u64", "bool", "true", wide, lambda x: True),
            ("u8", "u8", "if x==0 {255} else {x-1}", range(256), lambda x: (x-1) % 256),
            ("u8", "bool", "x!=0 && 100/x>1", range(256), lambda x: 1 <= x <= 50),
            ("u8", "bool", "x==0 || 100%x==0", range(256), lambda x: x == 0 or 100 % x == 0),
            ("u8", "bool", "x!=0 && 100%x==0", range(256),
             lambda x: x in (1, 2, 4, 5, 10, 20, 25, 50, 100)),
            ("u64", "u64", f"if x=={MAX} {{0}} else {{x+1}}", wide, lambda x: (x+1) % 2**64),
        ]:
            with self.subTest(body=body, arg=arg):
                source = f"fn scalar(x:{arg})->{result} ensures result==({body}); {{{body}}}"
                self.trusted.write_text(source)
                self.source.write_text(source)
                run(self.tool, "build", self.source, "--baseline", self.trusted,
                    "--backend", "direct", "--out", self.out, env=env, check=True)
                program = self.out / "program"
                records = "".join(f"0 {x}\n" for x in inputs)
                expected = "".join(f"{int(answer(x))}\n" for x in inputs)
                self.assertEqual(run(program, input=records, env=env, check=True).stdout, expected)
                invalid = {"bool": 2, "u8": 256, "u64": MAX + 1}[arg]
                self.assertEqual(run(program, input=f"0 {invalid}\n").returncode, 4)
                shutil.rmtree(self.out)

    @unittest.skipUnless(platform.system() == "Linux" and platform.machine() == "x86_64",
                         "requires Linux x86-64")
    def test_direct_helper_calls(self):
        env = self.direct_env()
        self.trusted.write_text("""
            fn gap(x:u64,y:u64)->u64 ensures result==(if x>y {x-y} else {0});
            {if x>y {x-y} else {0}}
            test empty { gap(3,8)==0 }
            fn pick(a:u64,flag:bool,b:u64,k:u8)->u64
            ensures result==(if flag && k>2 {a} else {b});
            {if flag && k>2 {a} else {b}}
            fn combine(x:u64,y:u64,z:u64)->u64
            {pick(gap(gap(x,y),z),y>z,gap(z,y),3)}
        """)
        self.source.write_bytes(self.trusted.read_bytes())
        self.build(("--backend", "direct"), env=env, check=True)
        records = ("2 100 19 7\n0 4 9\n1 37 1 98 2\n0 45 13\n"
                   "2 100 7 19\n1 37 1 98 3\n2 18446744073709551615 8 2\n")
        result = run(self.out / "program", input=records, env=env, check=True)
        self.assertEqual(result.stdout, "74\n0\n98\n32\n12\n37\n18446744073709551605\n")

    @unittest.skipUnless(platform.system() == "Linux" and platform.machine() == "x86_64",
                         "requires Linux x86-64")
    def test_direct_input_records(self):
        env = self.direct_env()
        self.trusted.write_text("""
            fn ratio(x:u64,d:u8,enabled:bool)->u64
            requires enabled && d!=0;
            requires 100/d>=2;
            ensures result==x;
            {x}
            fn echo(x:u64)->u64 {x}
        """)
        self.source.write_bytes(self.trusted.read_bytes())
        self.build(("--backend", "direct"), env=env, check=True)
        program = self.out / "program"
        prefix = "0 42 50 1\n"
        for records, replies in [("", ""), (" \r\n", ""), (prefix, "42\n"),
                                 (prefix + f"+01\t+00{MAX}", f"42\n{MAX}\n")]:
            result = run(program, input=records, env=env, check=True)
            self.assertEqual(result.stdout, replies)
        for bad in ["0", "0 8 1 \n", "1 +", "1 -1", "1 7x", "x", "2 8",
                    "4294967296 8 1 1", f"1 {MAX+1}", f"1 {MAX}0",
                    "0 8 256 1", "0 8 1 2", "0 8 1 0", "0 8 0 1", "0 8 51 1"]:
            with self.subTest(bad=bad):
                result = run(program, input=prefix + bad, env=env)
                self.assertEqual((result.returncode, result.stdout), (4, "42\n"))

    @unittest.skipUnless(platform.system() == "Linux" and platform.machine() == "x86_64",
                         "requires Linux x86-64")
    def test_direct_unary_preconditions(self):
        env = self.direct_env()
        self.trusted.write_text("""
            fn guarded(x:u8)->u8
            requires x!=0;
            requires x==1 || 100/x>1;
            ensures result==100/x;
            {100/x}
        """)
        self.source.write_bytes(self.trusted.read_bytes())
        self.build(("--backend", "direct"), env=env, check=True)
        program = self.out / "program"
        result = run(program, input="0 1 0 50 0 51 0 1", env=env)
        self.assertEqual((result.returncode, result.stdout), (4, "100\n2\n"))
        result = run(program, input="0 0", env=env)
        self.assertEqual((result.returncode, result.stdout), (4, ""))

    @unittest.skipUnless(platform.system() == "Linux" and platform.machine() == "x86_64",
                         "requires Linux x86-64")
    def test_direct_checked_arithmetic(self):
        env = self.direct_env()
        contract = "fn restore(x:u64)->u64 ensures result==x && result+1>x; "
        self.trusted.write_text(contract + "{x}")
        self.source.write_text(contract + "{(x/2)*2+x%2}")
        self.build(("--backend", "direct"), env=env, check=True)
        values = [0, 1, 2, 255, 256, 2**63, MAX - 1, MAX]
        records = "".join(f"0 {x}\n" for x in values)
        result = run(self.out / "program", input=records, env=env, check=True)
        self.assertEqual(result.stdout, "".join(f"{x}\n" for x in values))

    @unittest.skipUnless(platform.system() == "Linux" and platform.machine() == "x86_64",
                         "requires Linux x86-64")
    def test_direct_arithmetic_traps_only_when_evaluated(self):
        stage = self.tool.parent
        events = self.work / "events"
        program = self.work / "program"
        for arg, result, body, safe, answer, unsafe in [
            ("bool", "u8", "if x {1/0} else {7}", 0, 7, 1),
            ("bool", "bool", "x && 1/0==0", 0, 0, 1),
            ("bool", "bool", "x || 1%0==0", 1, 1, 0),
            ("bool", "u8", "if x {if !x {1/0} else {7}} else {1/0}", 1, 7, 0),
            ("u8", "u64", "if x+1>0 {256} else {0}", 254, 256, 255),
            ("u8", "u8", "x-1", 1, 0, 0),
            ("u64", "u64", "x+1", MAX-1, MAX, MAX),
            ("u64", "u64", "x*2", MAX//2, MAX-1, 2**63),
        ]:
            with self.subTest(body=body):
                self.source.write_text(f"fn check(x:{arg})->{result} ensures true; {{{body}}}")
                events.write_text(run(stage / "scan", self.source, "0", "0", check=True).stdout)
                words = self.work / "words"
                text = self.work / "text"
                text.write_text(run(stage / "project", "tokens", self.source, events, check=True).stdout)
                words.write_text(run(stage / "pure", text, events, "direct", "0", "65536", check=True).stdout)
                program.write_bytes(subprocess.check_output([stage / "elf", "0", words], timeout=10))
                program.chmod(0o700)
                self.assertEqual(run(program, input=f"0 {safe}\n", check=True).stdout, f"{answer}\n")
                trapped = run(program, input=f"0 {unsafe}\n")
                self.assertEqual((trapped.returncode, trapped.stdout), (3, ""))

    @unittest.skipUnless(platform.system() == "Linux" and platform.machine() == "x86_64",
                         "requires Linux x86-64")
    def test_required_direct_translation(self):
        env = self.direct_env()
        env["GILT_TRANSLATION_CHECKER"] = os.environ.get("GILT_TRANSLATION_CHECKER") or str(self.reference())
        source = "fn echo(x:u8)->u8 ensures result==213; {213}"
        self.trusted.write_text(source)
        self.source.write_text(source)
        flags = ("--backend", "direct", "--require-translation-validation", "--json")
        result = self.build(flags, env=env, check=True)
        report = json.loads(result.stdout)
        self.assertEqual(report, json.loads((self.out / "build.json").read_text()))
        self.assertTrue(report["executables_validated"])
        self.assertEqual(report["source_proof"]["status"], "passed")
        artifact, = report["artifacts"]
        self.assertEqual(artifact["translation_validation"], "passed")
        self.assertEqual(artifact["translation_checker"], "linux-x86-64-u8-v1")
        self.assertEqual(artifact["inputs_checked"], 256)
        self.assertIn("Linux x86-64 instruction decoder", artifact["translation_trust"])
        self.assertEqual(artifact["startup"], "passed")
        self.assertEqual(artifact["certificate_replay"], "not-run")
        self.assertEqual(artifact["execution"], "not-run")
        original = (self.out / "program").read_bytes()
        self.out.rename(self.work / "accepted")
        stage = shutil.copytree(self.tool.parent, self.work / "stage")
        emitter = stage / "elf"
        emitter.rename(stage / "original")
        emitter.write_text(f"""#!{sys.executable}
import subprocess, sys
image = subprocess.check_output([{str(stage / 'original')!r}, *sys.argv[1:]], close_fds=False)
instruction = bytes.fromhex("b8 d5 00 00 00")
assert image.count(instruction) == 1
sys.stdout.buffer.write(image.replace(instruction, bytes.fromhex("b8 d4 00 00 00")))
""")
        emitter.chmod(0o700)
        command = (stage / "gilt-driver", "build", self.source, "--baseline", self.trusted,
                   *flags, "--out", self.out)
        faulty = run(*command, env=env)
        self.assertNotEqual(faulty.returncode, 0)
        failure = json.loads(faulty.stdout)
        self.assertEqual(failure["source_proof"], report["source_proof"])
        self.assertEqual(failure.get("startup"), "passed", faulty)
        self.assertEqual(failure["translation_validation"], "failed")
        evidence = json.loads(failure["checker_output"])
        self.assertEqual(evidence["source_sha256"], report["source_sha256"])
        self.assertEqual((evidence["input"], evidence["expected"], evidence["actual"]), (0, 213, "212\n"))
        self.assertFalse(self.out.exists())
        (stage / "original").replace(emitter)
        run(*command, env=env, check=True)
        self.assertEqual((self.out / "program").read_bytes(), original)
        checker = env["GILT_TRANSLATION_CHECKER"]
        replay = run(checker, "validate-translation", self.source, self.out / "program", check=True)
        stale = self.work / "stale"
        (self.work / "receipt").write_text(replay.stdout.replace(str(self.out / "program"), "/proc/self/fd/3"))
        stale.write_text("#!/bin/sh\ncat receipt\n")
        stale.chmod(0o700)
        self.out.rename(self.work / "repaired")
        for path in (self.source, self.trusted):
            path.write_text(source.replace("213", "214"))
        mismatch = self.build(flags, env=dict(env, GILT_TRANSLATION_CHECKER=str(stale)))
        self.assertNotEqual(mismatch.returncode, 0)
        self.assertEqual(json.loads(mismatch.stdout)["translation_validation"], "incomplete")
        self.assertFalse(self.out.exists())
        for path in (self.source, self.trusted):
            path.write_text("fn echo(x:bool)->bool ensures result==x; {x}")
        unsupported = self.build(flags, env=env)
        self.assertNotEqual(unsupported.returncode, 0)
        rejection = json.loads(unsupported.stdout)
        self.assertEqual(json.loads(rejection["checker_output"])["translation_validation"], "unsupported")
        self.assertFalse(self.out.exists())

    @unittest.skipUnless(platform.system() == "Linux" and platform.machine() == "x86_64",
                         "requires Linux x86-64")
    def test_translation_requires_complete_evidence(self):
        env = self.refusal_env(self.direct_env())
        slow = self.work / "slow"
        slow.write_text("#!/bin/sh\nexec /bin/sleep 5\n")
        slow.chmod(0o700)
        for path in (self.source, self.trusted):
            path.write_text("fn echo(x:u8)->u8 ensures result==x; {x}")
        flags = ("--backend", "direct", "--require-translation-validation", "--json")
        for checker, options, status in (
            (str(self.work / "missing"), (), "unavailable"),
            ("/bin/true", (), "incomplete"),
            ("/bin/true", ("--translation-timeout-ms", "0"), "timed-out"),
            (str(slow), ("--translation-timeout-ms", "50"), "timed-out"),
        ):
            result = self.build((*flags, *options), env=dict(env, GILT_TRANSLATION_CHECKER=checker))
            self.assertEqual(result.returncode, 2, result)
            report = json.loads(result.stdout)
            self.assertFalse(report["executables_validated"])
            self.assertEqual(report["translation_validation"], status)
            if status in ("unavailable", "timed-out"):
                self.assertEqual(report["status"], "incomplete")
                self.assertEqual(report["code"], "missing-dependency" if status == "unavailable" else "proof-incomplete")
            self.assertEqual(report["source_proof"]["status"], "passed")
            self.assertFalse(self.out.exists())
        for options in (NATIVE_WEB, ("--target", "all"), ("--emit", "object")):
            self.assertNotEqual(self.build((*flags, *options), env=env).returncode, 0)
            self.assertFalse(self.out.exists())
        self.out.mkdir()
        (self.out / "program").write_bytes(b"previous")
        failed = self.build(flags, env=dict(env, GILT_TRANSLATION_CHECKER="/bin/false"))
        self.assertNotEqual(failed.returncode, 0)
        self.assertEqual((self.out / "program").read_bytes(), b"previous")
        self.assertFalse((self.out / "build.json").exists())

    @unittest.skipUnless(platform.system() == "Linux" and platform.machine() == "x86_64",
                         "requires Linux x86-64")
    def test_translation_failure_preserves_fresh_replay(self):
        _, baseline, producer, _, proof = self.boolean_certificate()
        certificate = self.work / "proof.json"
        certificate.write_text(json.dumps(proof))
        env = dict(self.direct_env(), GILT_REPLAY_PRODUCER_SHA256=producer,
                   GILT_TRANSLATION_CHECKER="/bin/false")
        failed = run(self.tool, "build", self.source, "--baseline", baseline,
                     "--require-replay", certificate, "--backend", "direct",
                     "--require-translation-validation", "--out", self.out, "--json", env=env)
        self.assertNotEqual(failed.returncode, 0)
        report = json.loads(failed.stdout)
        self.assertEqual(report["certificate_replay"], "passed")
        self.assertEqual(report["translation_validation"], "failed")
        self.assertFalse(self.out.exists())

    @unittest.skipUnless(platform.system() == "Linux" and platform.machine() == "x86_64",
                         "requires Linux x86-64")
    def test_direct_byte_executable_without_build_tools(self):
        env = self.direct_env()
        shadow = self.work / "sha256sum"
        shadow.unlink()
        write_exit_tool(shadow, 1)
        command = [self.tool, "build", self.source, "--baseline", self.trusted,
                   "--backend", "direct", "--out", self.out]
        inputs = "".join(f"0 {x}\n" for x in range(256))
        for path, reviewed, candidate, expected in [
            (str(self.work), "fn echo(x:u8)->u8 ensures result==x; {x}",
             "fn echo(x:u8)->u8 ensures result==x; {x}", range(256)),
            ("", "fn echo(x:u8)->u8 ensures result==213; {213}",
             "fn echo(x:u8)->u8 ensures result==213; {213}", [213] * 256),
        ]:
            env["PATH"] = path
            self.trusted.write_text(reviewed)
            self.source.write_text(candidate)
            built = run(*command, env=env, check=True)
            self.assertIn("backend: direct", built.stdout)
            self.assertEqual(built.stderr, "")
            program = self.out / "program"
            report = json.loads((self.out / "build.json").read_bytes())
            for name, path in [("source", self.source), ("baseline", self.trusted)]:
                self.assertEqual(report[f"{name}_sha256"], hashlib.sha256(path.read_bytes()).hexdigest())
            self.assertEqual(report["source_proof"]["status"], "passed")
            self.assertFalse(report["executables_validated"])
            components = ("gilt-driver driver compiler scan pure elf lower scalar.h scalar.mjs "
                          "scalar.smt2 baseline native_io.c runtime.c project samples response report projects").split()
            manifest = "".join(
                f"{hashlib.sha256((self.tool.parent / name).read_bytes()).hexdigest()}  {name}\n"
                for name in components
            )
            self.assertEqual(report["compiler_sha256"], hashlib.sha256(manifest.encode()).hexdigest())
            artifact, = report["artifacts"]
            self.assertEqual(artifact["sha256"], hashlib.sha256(program.read_bytes()).hexdigest())
            self.assertEqual(artifact["backend"], "direct")
            self.assertEqual(artifact["abi"], "x86_64-linux")
            self.assertEqual(artifact["startup"], "passed")
            self.assertEqual(artifact["execution"], "not-run")
            self.assertEqual(artifact["translation_validation"], "not-run")
            self.assertEqual(run(program, input=inputs, env=env, check=True).stdout,
                             "".join(f"{x}\n" for x in expected))
            self.assertEqual(run(program, input="0 256", env=env).returncode, 4)
            shutil.rmtree(self.out)

    @unittest.skipUnless(platform.system() == "Linux" and platform.machine() == "x86_64",
                         "requires Linux x86-64")
    def test_direct_build_rejects_unproved_or_unsupported_programs(self):
        reviewed = "fn echo(x:u8)->u8 ensures result==x; {x}"
        self.trusted.write_text(reviewed)
        command = [self.tool, "build", self.source, "--baseline", self.trusted,
                   "--backend", "direct", "--out", self.out]
        self.source.write_text(reviewed.replace("{x}", "{17}"))
        failed = run(*command)
        self.assertIn("counterexample: echo", failed.stderr)
        self.assertNotEqual(failed.returncode, 0)
        self.assertFalse(self.out.exists())
        for body in ["(x+1)-1", "if x==0 {1/x} else {x}"]:
            self.source.write_text(reviewed.replace("{x}", "{" + body + "}"))
            failed = run(*command)
            self.assertIn("counterexample: echo", failed.stderr)
            self.assertNotEqual(failed.returncode, 0)
            self.assertFalse(self.out.exists())
        failed = run(*command, "--target", "native", "--target", "web")
        self.assertIn("no native backend", failed.stderr)
        self.assertNotEqual(failed.returncode, 0)
        self.assertFalse(self.out.exists())

    @unittest.skipUnless(platform.system() == "Linux" and platform.machine() == "x86_64",
                         "requires Linux x86-64")
    def test_direct_bounded_precondition_arithmetic(self):
        reviewed = "fn echo(x:u8)->u8 requires x*2+1>255 && 255-x<128; {x}"
        self.trusted.write_text(reviewed)
        self.source.write_text(reviewed)
        self.build(("--backend", "direct"), env=self.direct_env(), check=True)
        program = self.out / "program"
        result = run(program, input="0 128\n0 255\n0 127\n")
        self.assertEqual((result.returncode, result.stdout), (4, "128\n255\n"))
        for x in range(128):
            rejected = run(program, input=f"0 {x}\n")
            self.assertEqual((rejected.returncode, rejected.stdout), (4, ""))

    @unittest.skipUnless(platform.system() == "Linux" and platform.machine() == "x86_64",
                         "requires Linux x86-64")
    def test_direct_mathematical_preconditions(self):
        self.trusted.write_text(f"""
fn echo(x:u64)->u64 requires x-1<x && x+1>x && x*2>=x; {{x}}
fn beyond(x:u64)->u64 requires x+1>{MAX}; {{x}}
fn negative(x:u64)->u64 requires x-1<0; {{x}}
""")
        self.source.write_bytes(self.trusted.read_bytes())
        self.build(("--backend", "direct"), env=self.direct_env(), check=True)
        program = self.out / "program"
        for bad in [f"1 {MAX-1}", "2 1"]:
            result = run(program, input=f"0 0\n0 {MAX}\n1 {MAX}\n2 0\n{bad}\n")
            self.assertEqual((result.returncode, result.stdout), (4, f"0\n{MAX}\n{MAX}\n0\n"))

    @unittest.skipUnless(platform.system() == "Linux" and platform.machine() == "x86_64",
                         "requires Linux x86-64")
    def test_direct_signed_products_and_division(self):
        self.trusted.write_text(f"""
fn product(x:u64,y:u64)->u64
  requires (0-x)*y*x < (0-{MAX})*{MAX};
{{y}}
fn divide(x:u64,y:u64)->u64
  requires y!=0;
  requires (0-x)/(0-y)==2 && (0-x)%y==0-1;
{{x}}
fn wide(x:u64)->u64
  requires x==0 || (x*x+x)/x==x+1 && (x*x+x)%(x+1)==0;
{{x}}
""")
        self.source.write_bytes(self.trusted.read_bytes())
        self.build(("--backend", "direct"), env=self.direct_env(), check=True)
        program = self.out / "program"
        for x, y in [(MAX, MAX), (MAX, 1), (MAX, 2), (2**32, MAX-1),
                     (2**32+1, MAX-1), (0, MAX), (2**48+7, 2**32+1)]:
            result = run(program, input=f"0 {x} {y}\n")
            expected = (0, f"{y}\n") if x*x*y > MAX*MAX else (4, "")
            self.assertEqual((result.returncode, result.stdout), expected, (x, y))
        for bad in ["1 1 0", "1 4 2", "1 7 2"]:
            result = run(program, input=f"2 0\n2 {MAX}\n1 {MAX} {MAX//2}\n1 5 2\n{bad}\n")
            self.assertEqual((result.returncode, result.stdout), (4, f"0\n{MAX}\n{MAX}\n5\n"))

    @unittest.skipUnless(platform.system() == "Linux" and platform.machine() == "x86_64",
                         "requires Linux x86-64")
    def test_direct_large_contract_literals_and_calls(self):
        reviewed = f"""
fn echo(x:u64)->u64 requires x+1<=18446744073709551616; {{x}}
fn check(x:u64)->u64
  requires x*x*x>={MAX**3};
  requires (0-x)+echo((x+1)-1)==0;
{{x}}
"""
        self.trusted.write_text(reviewed)
        self.source.write_text(reviewed)
        env = self.direct_env()
        self.build(("--backend", "direct"), env=env, check=True)
        result = run(self.out / "program", input=f"1 {MAX}\n1 {MAX-1}\n")
        self.assertEqual((result.returncode, result.stdout), (4, f"{MAX}\n"))
        shutil.rmtree(self.out)
        self.source.write_text(reviewed.replace("{x}", "{(x+1)-1}"))
        failed = self.build(("--backend", "direct"), env=env)
        self.assertEqual(failed.returncode, 2)
        self.assertIn("incomplete proof: cannot confirm witness", failed.stderr)
        self.assertIn("solver: sat", failed.stderr)
        self.assertFalse(self.out.exists())

    @unittest.skipUnless(platform.system() == "Linux" and platform.machine() == "x86_64",
                         "requires Linux x86-64")
    def test_direct_compilers_emit_identical_executables(self):
        reference = self.reference()
        for arg, result, body in [
            ("u8", "u8", "x"), ("u8", "u8", "0"), ("u8", "u8", "255"),
            ("u64", "u64", "x"), ("u64", "u64", str(MAX)),
            ("bool", "bool", "!x"), ("u64", "bool", "x>=4294967297"),
        ]:
            self.trusted.write_text(f"fn echo(x:{arg})->{result} ensures result==({body}); {{{body}}}")
            self.source.write_bytes(self.trusted.read_bytes())
            baseline = self.work / f"{arg}-{body}.json"
            run(reference, "baseline", self.trusted, "--out", baseline, check=True)
            images = []
            for tool in (reference, self.tool):
                out = self.work / f"{arg}-{body}-{len(images)}"
                run(tool, "build", self.source, "--baseline", baseline, "--backend", "direct",
                    "--out", out, check=True)
                images.append((out / "program").read_bytes())
            self.assertEqual(*images)

    @unittest.skipUnless(platform.system() == "Linux" and platform.machine() == "x86_64",
                         "requires Linux x86-64")
    def test_direct_runtime_operations_agree(self):
        self.source.write_text("""program {
            let x = arg(1);
            let a[2];
            assert(a[0] == 0);
            let i = 0;
            while i < 2 {
                let scratch[2];
                assert(scratch[1] == 0);
                scratch[1] = 9;
                i = i+1;
            }
            a[0] = x;
            a[1] = (x * 3 + 1) / 2;
            assert(a[1] >= x && x < 256);
            if x != 0 && x <= 254 { emit(65 + x % 2); }
            if x == 0 || x > 254 { emit(67); }
            print(a[1] - a[0]);
        }""")
        for i, tool in enumerate((self.reference(), self.tool)):
            app = self.work / str(i)
            run(tool, "runtime", self.source, "--backend", "direct", "--out", app, check=True)
            for x, expected in [(0, "C0\n"), (1, "B1\n"), (254, "A127\n"), (255, "C128\n")]:
                self.assertEqual(run(app / "program", str(x), check=True).stdout, expected)
            self.assertNotEqual(run(app / "program", "256").returncode, 0)

    def test_options_cannot_be_paths(self):
        self.source.write_text("program { assert(0); }")
        self.trusted.write_text("fn id(x:u8)->u8 ensures result==x; {x}")
        candidate = self.work / "policy.gilt"
        candidate.write_text("fn id(x:u8)->u8 ensures result==x; {x}")
        original = set(self.work.iterdir())
        for args in [
            ("runtime", self.source, "--out"),
            ("runtime", self.source, "--backend", "direct", "--out"),
            ("runtime", self.source, "--backend"),
            ("baseline", candidate, "--out"),
            ("prove", candidate, "--baseline"),
            ("build", candidate, "--baseline", self.trusted, "--out"),
            ("build", candidate, "--out", self.out, "--baseline"),
            ("rebuild",),
            ("bootstrap",),
        ]:
            for value in [("--verify",), ("-x",), ("",), ()]:
                with self.subTest(args=args, value=value):
                    result = run(self.tool, *args, *value, cwd=self.work)
                    self.assertEqual(result.returncode, 2, result.stderr)
                    self.assertIn("expected", result.stderr)
                    self.assertEqual(set(self.work.iterdir()), original)

    def test_standalone_version_matches_reference(self):
        expected = b"gilt " + (ROOT / "VERSION").read_bytes().rstrip(b"\n") + b"\n"
        for compiler in (self.reference(), self.tool):
            output = subprocess.run([compiler, "--version"], env={"PATH": ""}, cwd=self.work,
                                    capture_output=True, check=True)
            self.assertEqual((output.stdout, output.stderr), (expected, b""))

    def test_standalone_skill_example(self):
        skill = (ROOT / "skills/gilt-standalone/SKILL.md").read_text()
        source = skill.split("```gilt\n")[1].split("```")[0]
        commands = skill.split("```sh\n")[1].split("```")[0].splitlines()
        self.assertEqual(commands, ["gilt samples keep.gilt", "gilt check keep.gilt --json"])
        for faulty in (False, True):
            body = source.replace("    n\n", "    if n == 255 { 0 } else { n }\n") if faulty else source
            (self.work / "keep.gilt").write_text(body)
            samples, check = [run(self.tool, *line.split()[1:], cwd=self.work, env={"PATH": ""})
                              for line in commands]
            if faulty:
                self.assertNotEqual(samples.returncode, 0)
                self.assertEqual(check.returncode, 1, check)
                self.assertEqual(json.loads(check.stdout)["diagnostics"][0]["counterexample"], {"n": 255})
            else:
                self.assertEqual((samples.returncode, samples.stdout), (0, "examples passed: 1\n"))
                self.assertEqual(check.returncode, 0, check)
                self.assertEqual(json.loads(check.stdout)["functions"], [
                    {"name": "keep", "status": "verified", "admitted_inputs": 256, "total_inputs": 256}])

    def test_driver_help_and_targets(self):
        driver = self.tool
        env = {"PATH": "", "CC": "absent cc", "GILT_Z3": "absent-z3"}
        for flag in ("--version", "-V"):
            result = run(driver, flag, cwd=self.work, env=env, check=True)
            self.assertEqual((result.stdout, result.stderr),
                             ("gilt " + (ROOT / "VERSION").read_text().strip() + "\n", ""))
        skills = run(driver, "skills", cwd=self.work, env=env, check=True)
        self.assertEqual(skills.stderr, "")
        self.assertEqual(skills.stdout, (ROOT / "skills/gilt-standalone/SKILL.md").read_text())
        self.assertIn("`Option<u8>`. One optional byte has 257 inputs: `None` and `Some(0)` through `Some(255)`.",
                      " ".join(skills.stdout.split()))
        self.assertIn("`Option<bool>` has three inputs: `None`, `Some(false)` and `Some(true)`.",
                      " ".join(skills.stdout.split()))
        self.assertIn("`Result<bool,bool>` checks `Ok(false)`, `Ok(true)`, `Err(false)` and `Err(true)` in order.",
                      " ".join(skills.stdout.split()))
        self.assertIn("definitions and bindings produced by `baseline --pin-dependencies`",
                      " ".join(skills.stdout.split()))
        self.assertEqual(list(self.work.iterdir()), [])
        for args in [("-h",), ("--help",), *((name, "--help") for name in
                     ("init", "workspace", "check", "test", "verify", "build"))]:
            with self.subTest(args=args):
                help_text = run(driver, *args, cwd=self.work, env=env, check=True)
                self.assertEqual(help_text.stderr, "")
                self.assertIn("gilt baseline SOURCE [--pin-dependencies] --out FILE", help_text.stdout.splitlines())
                for request in ("--version", "-V", "skills", "init DIR --app counter|checklist|catalog"):
                    self.assertIn(f"gilt {request}", help_text.stdout.splitlines())
                for command in ("bootstrap", "rebuild", "init", "check", "test", "verify", "workspace", "build"):
                    self.assertIn(f"gilt {command} ", help_text.stdout)
        for args in [(), ("oops",), ("build", "--list-targets", "--out", self.out),
                     ("test", "--json", "--jsonl"), ("check", "--json", "--json")]:
            result = run(driver, *args, env=env)
            self.assertEqual(result.returncode, 2, result)
            self.assertTrue(result.stderr or result.stdout)
            self.assertFalse(self.out.exists())
        for key in ("GILT_TOKEN_BYTES", "GILT_ARITHMETIC_WORDS"):
            for value in ("0", "-1", "x", "1\n2", "1" * 19):
                result = run(driver, "init", self.out, cwd=self.work, env=env | {key: value})
                self.assertEqual((result.returncode, result.stdout, result.stderr),
                                 (2, "", f"gilt: invalid {key}\n"))
                self.assertFalse(list(self.work.iterdir()))
        listing = run(driver, "build", "--list-targets", env=env, check=True).stdout
        for row in ("verification missing absent-z3", "native exe c missing absent cc",
                    "native exe llvm missing clang, missing ld.bfd",
                    "native sharedlib llvm missing clang, missing ld.bfd",
                    "native sharedlib c missing absent cc",
                    "native exe direct available x86_64-linux", "web exe unsupported",
                    "web module javascript missing node", "wasm module c missing clang, missing wasm-ld, missing node"):
            self.assertIn(row, listing.splitlines())
        compiler = self.work / "cc"
        compiler.write_text("#!/bin/sh\nexit 1\n")
        compiler.chmod(0o700)
        for name in ("clang", "wasm-ld"):
            (self.work / name).symlink_to(compiler)
        listing = run(driver, "build", "--list-targets", env={"PATH": str(self.work), "CC": "cc"},
                      check=True).stdout
        self.assertIn("native exe c available cc", listing.splitlines())
        self.assertIn("wasm module c available clang, available wasm-ld, missing node", listing.splitlines())

    def test_catalog_search_contract(self):
        catalog = ROOT / "examples/catalog"
        baseline = catalog / "search.contracts.json"
        source = catalog / "search.gilt"
        trusted = baseline.read_bytes()

        def prove(candidate, exit_code, status, env=None):
            result = run(self.tool, "prove", candidate, "--baseline", baseline, "--json", env=env)
            self.assertEqual(result.returncode, exit_code, result)
            report = json.loads(result.stdout)
            self.assertEqual(report["status"], status, report)
            self.assertEqual(baseline.read_bytes(), trusted)
            return report

        report = prove(source, 0, "passed")
        decisions = json.loads(trusted)["functions"]
        self.assertEqual({f["name"]: f["status"] for f in report["functions"]},
                         dict.fromkeys(decisions, "verified"))

        text = source.read_text()
        self.source.write_text(text.replace("active && ticket == epoch", "ticket == epoch"))
        issue = prove(self.source, 1, "failed")["diagnostics"][0]
        self.assertEqual(issue["message"], "counterexample: publish")
        inputs = issue["counterexample"]
        self.assertEqual(inputs["active"], "0")
        self.assertEqual(inputs["ticket"], inputs["epoch"])

        self.source.write_text(text.replace("result == (active && (ticket == epoch))", "true"))
        issue = prove(self.source, 1, "failed")["diagnostics"][0]
        self.assertEqual(issue["message"], "contract changed")

        solver = self.work / "solver"
        unknown = "printf '" + "sat\\nunknown\\n" * len(decisions) + "'"
        for answer, message in [(unknown, "unknown"), ("exit 124", "timeout")]:
            with self.subTest(message=message):
                solver.write_text("#!/bin/sh\nif [ \"$1\" = -version ]; then echo 'Z3 version fixture'; "
                                  f"else cat >/dev/null; {answer}; fi\n")
                solver.chmod(0o700)
                report = prove(source, 2, "incomplete", dict(os.environ, GILT_Z3=str(solver)))
                self.assertIn(message, report["diagnostics"][0]["message"])

    def test_catalog_search_histories(self):
        catalog = ROOT / "examples/catalog"
        run(self.tool, "build", catalog / "search.gilt", "--baseline",
            catalog / "search.contracts.json", "--target", "web", "--emit", "module",
            "--out", self.out, check=True)
        run("node", catalog / "check-search.mjs", self.out / "program.mjs", check=True)

    def test_driver_baseline(self):
        source = self.source
        driver = self.tool
        out = self.work / "trusted.json"
        args = (driver, "baseline", source, "--out", out)
        solver = self.work / "inconclusive"
        solver.write_text("#!/bin/sh\nif [ \"$1\" = -version ]; then echo 'Z3 version fixture'; "
                          "else cat >/dev/null; printf 'sat\\nunknown\\n'; fi\n")
        solver.chmod(0o700)
        for code, env, status, diagnostic in [
            ("fn keep(x:u8)->u8 ensures result==x; {0}", os.environ, 1, "counterexample: keep"),
            ("fn keep(x:u8)->u8 {x} test wrong { keep(1)==0 }", os.environ, 1, "failed test: wrong"),
            ("fn keep(x:u8)->u8 ensures result==x; {x}", {"PATH": ""}, 2,
             "incomplete [missing-dependency]: missing Z3 executable"),
            ("fn keep(x:u8)->u8 ensures result==x; {x}", dict(os.environ, GILT_Z3=str(solver)), 2,
             "incomplete [proof-inconclusive]: solver returned unknown"),
        ]:
            source.write_text(code)
            result = run(*args, env=env)
            self.assertEqual(result.returncode, status, result)
            self.assertIn(diagnostic, result.stderr)
            self.assertFalse(out.exists())
        run(*args, env=self.direct_env(), check=True)
        original = out.read_bytes()
        self.assertIn(b"keep", original)
        run(driver, "prove", source, "--baseline", out, check=True)
        source.write_text("fn keep(x:u8)->u8 ensures result==0; {0}")
        self.assertEqual(run(*args).returncode, 2)
        self.assertEqual(out.read_bytes(), original)
        self.assertNotEqual(run(driver, "prove", source, "--baseline", out).returncode, 0)
        out.unlink()
        source.write_text("fn broken(")
        self.assertEqual(run(*args).returncode, 2)
        self.assertFalse(out.exists())

    def test_target_listing_and_build_diagnostics(self):
        env = dict(os.environ, CC="missing-cc", GILT_Z3="missing-z3")
        rows = run(self.tool, "build", "--list-targets", env=env, check=True).stdout
        self.assertIn("native exe c missing missing-cc", rows)
        self.assertIn("web exe unsupported", rows)
        self.assertIn("translation validation native exe direct linux-x86-64-u8-v1", rows)
        self.assertIn("wasm module", rows)
        self.assertIn("missing-z3", rows)
        self.source.write_text("fn identity(x:u8)->u8 ensures result==x; {x}")
        self.trusted.write_text("fn identity(x:u8)->u8 ensures result==x; {x}")
        env = dict(os.environ, CC="missing-cc")
        for target, diagnostic in [
            ("native", "missing C compiler: set CC or install gcc"),
            ("web", "use --target web or --target wasm with --emit module"),
            ("both", "expected build"),
        ]:
            result = run(self.tool, "build", self.source, "--baseline", self.trusted,
                         "--target", target, "--emit", "exe", "--out", self.out, env=env)
            self.assertEqual(result.returncode, 2)
            self.assertIn(diagnostic, result.stderr)
            self.assertFalse(self.out.exists())

    @unittest.skipUnless(platform.system() == "Linux" and platform.machine() == "x86_64",
                         "requires Linux x86-64")
    def test_direct_build_needs_solver_without_shell_utilities(self):
        self.trusted.write_text("fn identity(x:u8)->u8 ensures result==x; {x}")
        self.source.write_bytes(self.trusted.read_bytes())
        env = {"PATH": "", "GILT_Z3": "missing-z3"}
        flags = ("--target", "all", "--emit", "exe", "--backend", "direct")
        rows = run(self.tool, "build", "--list-targets", env=env, check=True).stdout
        self.assertIn("verification missing missing-z3", rows)
        failed = self.build(flags, env=env)
        self.assertEqual(failed.returncode, 2, failed)
        self.assertIn("missing Z3 executable", failed.stderr)
        self.assertFalse(self.out.exists())
        self.assertFalse(list(self.work.glob(".gilt.*")))
        env["GILT_Z3"] = shutil.which(os.environ.get("GILT_Z3", "z3"))
        self.build(flags, env=env, check=True)
        report = json.loads((self.out / "build.json").read_bytes())
        self.assertEqual([(a["target"], a["backend"]) for a in report["artifacts"]],
                         [("native", "direct")])

    def test_driver_interrupt_after_native_startup(self):
        driver = self.tool
        previous = self.work / "previous"
        previous.mkdir()
        (previous / "program").write_bytes(b"previous")
        self.source.write_text("fn identity(x:u8)->u8 ensures result==x; {x}\n")
        self.trusted.write_text("fn identity(x:u8)->u8 ensures result==x; {x}\n")
        node = self.work / "node"
        node.write_text(f"""#!{sys.executable}
import os, signal, sys
if "identity" in sys.stdin.read():
    os.kill(os.getppid(), signal.SIGTERM)
""")
        node.chmod(0o700)
        env = dict(os.environ, PATH=f"{self.work}:{os.environ['PATH']}", TMPDIR=str(self.work))
        before = {p: p.read_bytes() for p in self.work.rglob("*") if p.is_file()}
        result = run(driver, "build", self.source, "--baseline", self.trusted, *NATIVE_WEB,
                     "--out", self.out, cwd=self.work, env=env)
        self.assertEqual(result.returncode, -signal.SIGTERM, result)
        self.assertFalse(self.out.exists())
        self.assertFalse(list(self.work.glob(".gilt.*")))
        self.assertEqual({p: p.read_bytes() for p in self.work.rglob("*") if p.is_file()}, before)

    def test_repeated_targets_and_atomic_publication(self):
        self.source.write_text("fn identity(x:u8)->u8 ensures result==x; {x}")
        self.trusted.write_bytes(self.source.read_bytes())
        command = [self.tool, "build", self.source, "--baseline", self.trusted, "--out", self.out]
        obsolete = run(*command, "--target", "both")
        self.assertEqual(obsolete.returncode, 2)
        self.assertIn("--target native|web|wasm|all", obsolete.stderr)
        self.assertFalse(self.out.exists())
        flags = ["--target", "web", *NATIVE_WEB]
        missing = run(*command, "--target", "all", env=dict(os.environ, CC="missing-cc"))
        self.assertEqual(missing.returncode, 2)
        self.assertIn("missing C compiler", missing.stderr)
        self.assertFalse(self.out.exists())
        previous = self.work / "previous"
        run(self.tool, "build", self.source, "--baseline", self.trusted,
            *flags, "--out", previous, check=True)
        marker = self.root / "web-failure"
        self.addCleanup(marker.unlink, missing_ok=True)
        compiler = self.work / "instrument"
        compiler.write_text("""#!/bin/sh
{
    cat
    echo 'static void __attribute__((constructor)) started(void) {
        FILE *f = fopen(getenv("MARKER"), "w");
        if (f) { fputs("native", f); fclose(f); }
    }'
} | "$REAL_CC" "$@"
""")
        compiler.chmod(0o700)
        fail = self.work / "fail.cjs"
        fail.write_text("""
const {readFileSync, writeFileSync} = require('node:fs');
process.on('beforeExit', () => {
    if (readFileSync(process.env.MARKER, 'utf8') === 'native') {
        writeFileSync(process.env.MARKER, 'web');
        throw Error('web failure after native execution');
    }
});
""")

        def snapshot():
            return {p.relative_to(self.work): (p.lstat().st_mode, p.read_bytes() if p.is_file() else None)
                    for p in self.work.rglob("*")}

        before = snapshot()
        env = dict(os.environ, MARKER=str(marker), NODE_OPTIONS=f'--require="{fail}"',
                   CC=str(compiler), REAL_CC=os.environ.get("CC", "gcc"))
        failed = run(*command, *flags, env=env)
        self.assertEqual(failed.returncode, 2, failed)
        self.assertEqual(marker.read_text(), "web")
        self.assertEqual(snapshot(), before)
        self.assertIn("web startup failed", failed.stderr)
        result = run(*command, *flags, check=True)
        self.assertEqual(result.stdout.count("target: native; backend: c; startup: passed"), 1)
        self.assertEqual(result.stdout.count("target: web; backend: javascript; startup: passed"), 1)
        self.assertTrue((self.out / "program.mjs").is_file())
        self.assertFalse((self.out / "program.wasm").exists())
        published = snapshot()
        refused = run(*command, *flags)
        self.assertEqual(refused.returncode, 2)
        self.assertIn("cannot publish build to a new directory", refused.stderr)
        self.assertEqual(snapshot(), published)
        self.assertEqual(run(self.out / "program", input="0 42\n", check=True).stdout, "42\n")

    def test_module_selection(self):
        self.trusted.write_text("fn identity(x:u8)->u8 ensures result==x; {x}")
        self.source.write_bytes(self.trusted.read_bytes())
        env = self.direct_env()
        env["CC"] = "missing-cc"
        flags = ("--emit", "module", "--target", "all", "--target", "web")
        for name, diagnostic in [("node", "missing Node.js"), ("clang", "missing clang")]:
            failed = self.build(flags, env=env)
            self.assertEqual(failed.returncode, 2)
            self.assertIn(diagnostic, failed.stderr)
            self.assertFalse(self.out.exists())
            if name == "node":
                (self.work / name).symlink_to(shutil.which(name))
        self.build(("--emit", "module", "--target", "web"), env=env, check=True)
        report = json.loads((self.out / "build.json").read_bytes())
        self.assertEqual([a["path"] for a in report["artifacts"]], ["program.mjs"])
        self.assertFalse((self.out / "program").exists())
        if not MISSING:
            shutil.rmtree(self.out)
            self.build(flags, env=dict(os.environ, CC="missing-cc"), check=True)
            report = json.loads((self.out / "build.json").read_bytes())
            self.assertEqual([a["target"] for a in report["artifacts"]], ["web", "wasm"])
            self.assertEqual([a["startup"] for a in report["artifacts"]], ["passed", "not-run"])
            for artifact in report["artifacts"]:
                self.assertEqual(artifact["execution"], "not-run")
                self.assertEqual(artifact["translation_validation"], "not-run")

    def test_backend_coverage(self):
        self.source.write_text("fn identity(x:u8)->u8 ensures result==x; {x}")
        self.trusted.write_bytes(self.source.read_bytes())
        self.build(TARGETS, check=True)
        self.assertEqual(run(self.out / "program", input="0 42\n", check=True).stdout, "42\n")
        run("node", "--input-type=module", "-e",
            "import {identity} from './program.mjs'; if(identity(42)!==42) process.exit(1)",
            cwd=self.out, check=True)
        backends = f"{platform.system()} {platform.machine()}: native, JavaScript"
        if MISSING:
            self.skipTest(f"{backends} passed; Wasm missing: {', '.join(MISSING)}")
        run("node", "-e", """
            const bytes = require('fs').readFileSync('program.wasm');
            const app = new WebAssembly.Instance(new WebAssembly.Module(bytes));
            if (app.exports.identity(42) !== 42) process.exit(1);
        """, cwd=self.out, check=True)
        print(f"Standalone execution passed on {backends}, Wasm")

    def setUp(self):
        tmp = tempfile.TemporaryDirectory(dir=self.root)
        self.addCleanup(tmp.cleanup)
        self.work = Path(tmp.name)
        self.source = self.work / "input.gilt"
        self.trusted = self.work / "reviewed.gilt"
        self.out = self.work / "app"

    def test_installed_package_api(self):
        src = self.work / "src"
        src.mkdir()
        (src / "prices.gilt").write_text(
            "fn limit(x:u8)->bool {x <= 50}\n"
            "fn valid(x:u8)->bool {limit(x)}\n"
            "fn compute(x:u8)->u8 {x}\n"
            "fn discount(x:u8)->u8 requires valid(x); ensures result == x; {compute(x)}\n")
        (src / "lookup.gilt").write_text("fn find(x:Result<bool,u8>)->Result<bool,u8> {x}")
        package = {"name": "shop", "version": "1.2.3", "exports": [
            {"module": "prices", "symbols": ["discount"]},
            {"module": "lookup", "symbols": ["find"]}]}
        (self.work / "gilt.json").write_text(json.dumps({
            "edition": 1, "sources": ["src"], "package": package,
            "verify": {"contracts": "contracts.json", "proof": "required"}}))
        command = (self.tool, "package", "api")
        api = json.loads(run(*command, "--json", cwd=src, check=True).stdout)
        self.assertEqual((api["schema_version"], api["name"], api["version"]), (1, "shop", "1.2.3"))
        self.assertEqual(set(api["exports"]), {"prices.discount", "lookup.find"})
        discount = api["exports"]["prices.discount"]
        self.assertEqual(discount["parameters"], [["x", "u8"]])
        self.assertEqual(discount["returns"], "u8")
        self.assertEqual(discount["requires"], ["valid(x)"])
        self.assertEqual(discount["ensures"], ["(result == x)"])
        self.assertEqual(discount["dependencies"], ["prices.limit", "prices.valid"])
        self.assertEqual(api["definitions"]["prices.limit"]["body"], "x <= 50")
        self.assertEqual(api["types"]["u8"], {"kind": "integer", "min": "0", "max": "255"})
        self.assertEqual(api["exports"]["lookup.find"]["returns"], "Result<bool, u8>")
        self.assertEqual(api["types"]["Result<bool, u8>"], {
            "kind": "union", "variants": [["Ok", "bool"], ["Err", "u8"]]})
        human = run(*command, self.work, check=True).stdout
        self.assertIn("prices.discount(x: u8) -> u8", human)
        self.assertNotIn("prices.compute", human)
        run(self.tool, "check", cwd=self.work, check=True)

    def docs_project(self):
        source = self.work / "src" / "prices.gilt"
        source.parent.mkdir()
        source.write_text(
            "//! Café prices.\n"
            "/// Private sentinel.\nfn secret(x:u8)->u8 {x}\n"
            "/// Keep \"<script>\" & </script>.\n"
            "/// Accept up to 50.\n"
            "fn discount(x:u8)->u8 requires x <= 50; ensures result == x; {x}\n")
        (self.work / "gilt.json").write_text(json.dumps({
            "edition": 1, "sources": ["src"],
            "package": {"name": "shop", "version": "1.2.3",
                        "exports": [{"module": "prices", "symbols": ["discount"]}]},
            "verify": {"contracts": "contracts.json", "proof": "required"}}))
        return source

    def test_installed_public_docs(self):
        source = self.docs_project()
        result = run(self.tool, "docs", "--json", cwd=source.parent, check=True)
        docs = json.loads(result.stdout)
        self.assertEqual((docs["schema_version"], docs["name"], docs["version"]), (1, "shop", "1.2.3"))
        self.assertEqual(docs["modules"]["prices"]["overview"], "Café prices.")
        self.assertEqual(list(docs["exports"]), ["prices.discount"])
        symbol = docs["exports"]["prices.discount"]
        self.assertEqual(symbol["description"], 'Keep "<script>" & </script>.\nAccept up to 50.')
        self.assertEqual(symbol["parameters"], [["x", "u8"]])
        self.assertEqual(symbol["returns"], "u8")
        self.assertEqual(docs["types"]["u8"], {"kind": "integer", "min": "0", "max": "255"})
        self.assertEqual(symbol["requires"], ["(x <= 50)"])
        self.assertEqual(symbol["ensures"], ["(result == x)"])
        self.assertEqual(symbol["file"], "src/prices.gilt")
        self.assertEqual(source.read_bytes()[symbol["start"]:symbol["end"]],
                         b"fn discount(x:u8)->u8 requires x <= 50; ensures result == x; {x}")
        self.assertNotIn("secret", result.stdout)
        self.assertNotIn("Private sentinel", result.stdout)
        self.assertFalse((self.work / ".gilt/docs").exists())

    def docs_examples(self, *names):
        source = self.docs_project()
        source.write_text(source.read_text() +
                          "test boundary { discount(50) == 50 }\n"
                          "test stale { discount(30) == 29 }\n")
        manifest = self.work / "gilt.json"
        project = json.loads(manifest.read_text())
        project["package"]["examples"] = {"prices.discount": [f"src/prices.gilt::{n}" for n in names]}
        manifest.write_text(json.dumps(project))
        return source

    def test_docs_selected_example(self):
        source = self.docs_examples("boundary")
        env = dict(os.environ, GILT_Z3="missing-z3")
        result = run(self.tool, "docs", self.work, "--json", env=env, check=True)
        symbol = json.loads(result.stdout)["exports"]["prices.discount"]
        self.assertEqual(symbol["proof"]["status"], "incomplete")
        example, = symbol["examples"]
        self.assertEqual(example["id"], "src/prices.gilt::boundary")
        self.assertEqual(example["inputs"], ["50"])
        self.assertEqual(example["expected"], "50")
        self.assertEqual(example["status"], "passed")
        self.assertEqual(example["file"], "src/prices.gilt")
        self.assertEqual(source.read_bytes()[example["start"]:example["end"]], b"discount(50) == 50")
        run(self.tool, "docs", self.work, env=env, check=True)
        html = (self.work / ".gilt/docs/index.html").read_text()
        for text in ("Proof incomplete", "Example passed", "discount(50)", "Expected: 50"):
            self.assertIn(text, html)
        self.assertNotIn("stale", html)
        self.assertNotIn("Proof verified", html)

    def test_docs_example_diagnostics(self):
        source = self.docs_examples("stale", "bound")
        failed = self.work / ".gilt/failed.json"
        failed.parent.mkdir()
        failed.write_text("[]")
        before = source.read_bytes()
        result = run(self.tool, "docs", self.work, "--json")
        self.assertEqual(result.returncode, 1)
        docs = json.loads(result.stdout)
        example, = docs["exports"]["prices.discount"]["examples"]
        self.assertEqual((example["status"], example["expected"]), ("failed", "29"))
        issue, missing = docs["diagnostics"]
        self.assertEqual(issue["file"], "src/prices.gilt")
        self.assertEqual(before[issue["start"]:issue["end"]], b"discount(30) == 29")
        self.assertEqual(missing["file"], "gilt.json")
        self.assertEqual(missing["field"], "package.examples.prices.discount[1]")
        self.assertIn("src/prices.gilt::bound", missing["message"])
        preview = run(self.tool, "docs", self.work)
        self.assertEqual(preview.returncode, 1)
        self.assertIn("src/prices.gilt:", preview.stderr)
        self.assertIn("discount(30) == 29", preview.stderr)
        self.assertIn(missing["field"], preview.stderr)
        html = (self.work / ".gilt/docs/index.html").read_text()
        self.assertIn("Example failed", html)
        self.assertIn("Expected: 29", html)
        self.assertEqual(source.read_bytes(), before)
        self.assertEqual(failed.read_text(), "[]")

    def test_docs_require_a_public_call_and_literal_expectation(self):
        source = self.docs_examples("other", "compound")
        source.write_text(source.read_text() +
                          "test other { secret(50) == 50 }\n"
                          "test compound { discount(30) == 29 || true }\n")
        result = run(self.tool, "docs", self.work, "--json")
        self.assertEqual(result.returncode, 1)
        docs = json.loads(result.stdout)
        self.assertEqual(docs["exports"]["prices.discount"]["examples"], [])
        self.assertEqual([d["code"] for d in docs["diagnostics"]], ["example-shape"] * 2)
        manifest = self.work / "gilt.json"
        project = json.loads(manifest.read_text())
        for invalid in (None, [], {"prices.secret": []}, {"prices.discount": "boundary"}):
            project["package"]["examples"] = invalid
            manifest.write_text(json.dumps(project))
            result = run(self.tool, "docs", self.work, "--json")
            self.assertEqual(result.returncode, 1)
            issue, = json.loads(result.stdout)["diagnostics"]
            self.assertEqual(issue["file"], "gilt.json")
            self.assertTrue(issue["field"].startswith("package.examples"))

    def test_docs_keep_module_boundaries(self):
        source = self.docs_project()
        other = source.with_name("offers.gilt")
        other.write_text(
            "//! Special offers.\n"
            "/// Private condition.\nfn allowed(x:u8)->bool {x <= 30}\n"
            "/// Return the offer.\nfn discount(x:u8)->u8 requires allowed(x); {x}\n")
        manifest = self.work / "gilt.json"
        project = json.loads(manifest.read_text())
        project["package"]["exports"].append({"module": "offers", "symbols": ["discount"]})
        manifest.write_text(json.dumps(project))
        result = run(self.tool, "docs", "--json", cwd=self.work, check=True)
        docs = json.loads(result.stdout)
        self.assertEqual(docs["modules"]["offers"]["overview"], "Special offers.")
        offer = docs["exports"]["offers.discount"]
        self.assertEqual(offer["description"], "Return the offer.")
        self.assertEqual(offer["requires"], ["allowed(x)"])
        self.assertNotIn("offers.allowed", result.stdout)
        self.assertNotIn("Private condition", result.stdout)
        self.assertNotIn("x <= 30", result.stdout)
        singular = run(self.tool, "doc", "--json", cwd=self.work)
        self.assertEqual(singular.returncode, 2)
        self.assertEqual(json.loads(singular.stdout)["diagnostics"][0]["code"], "unsupported-command")

    def test_docs_proof_scope(self):
        source = self.docs_project()

        def proof(**env):
            result = run(self.tool, "docs", self.work, "--json", env=dict(os.environ, **env), check=True)
            return json.loads(result.stdout)["exports"]["prices.discount"]["proof"]

        verified = proof()
        self.assertEqual(verified["status"], "verified")
        self.assertEqual(verified["mode"], "inline")
        self.assertEqual(verified["domain"], "Declared parameter types and requires clauses")
        self.assertEqual(proof(GILT_Z3="missing-z3")["status"], "incomplete")
        original = source.read_text()
        source.write_text(original.replace("secret(x:u8)->u8 {x}", "secret(x:u8)->u8 ensures result == x; {0}"))
        self.assertEqual(proof()["status"], "verified")
        run(self.tool, "docs", self.work, check=True)
        self.assertIn("Module verification failed", (self.work / ".gilt/docs/index.html").read_text())
        source.write_text(original.replace("ensures result == x; {x}", "ensures result == x; {0}"))
        failed = proof()
        self.assertEqual(failed["status"], "failed")
        self.assertIn("result", failed["diagnostic"]["expression"])
        self.assertIn(int(failed["diagnostic"]["counterexample"]["x"]), range(1, 51))

    def check_docs(self, status, *args):
        def snapshot():
            return {p: (p.stat().st_mtime_ns, p.read_bytes() if p.is_file() else None)
                    for p in self.work.rglob("*")}

        before = snapshot()
        result = run(self.tool, "docs", "--check", *args, cwd=self.work)
        self.assertEqual(snapshot(), before)
        self.assertEqual(result.returncode, status, result)
        return result

    def test_docs_check(self):
        source = self.docs_examples("boundary")
        self.check_docs(0)
        preview = self.work / ".gilt/docs/index.html"
        preview.parent.mkdir(parents=True)
        preview.write_text("existing preview")
        self.check_docs(0)
        original = source.read_text()
        for text, reason, token in (
            (original.split("\n", 1)[1], "module overview", b""),
            (original.replace("/// Accept up to 50.", ""), "description", b"fn discount"),
            (original.replace("== 50 }", "== 49 }"), "failed", b"discount(50) == 49"),
        ):
            with self.subTest(reason=reason):
                source.write_text(text)
                result = self.check_docs(1)
                self.assertIn(f"src/prices.gilt: bytes {text.encode().index(token)}..", result.stderr)
                self.assertIn(reason, result.stderr)
                self.assertIn("prices", result.stderr)
                issue, = json.loads(self.check_docs(1, "--json").stdout)["diagnostics"]
                self.assertEqual(issue["start"], text.encode().index(token))
                self.assertIn(reason, issue["message"])
        self.check_docs(2, "--open")

    def test_docs_check_guide_links(self):
        self.docs_project()
        guide = self.work / "guides/start.md"
        guide.parent.mkdir()
        prefix = "# Café\r\n\r\n`[ignore](#missing)` [API](#prices.discount) [types](#types)\r\n\r\n"
        guide.write_text(prefix + "[module](#module-prices) [home](./index.html#prices.discount)")
        self.check_docs(0)
        run(self.tool, "docs", cwd=self.work, check=True)
        for target in ("#prices.secret", "missing.html", "index.html#bad", "../index.html", "javascript:void"):
            with self.subTest(target=target):
                guide.write_text(prefix + f"See [this]({target}).")
                result = self.check_docs(1, "--json")
                issue, = json.loads(result.stdout)["diagnostics"]
                self.assertEqual(issue["file"], "guides/start.md")
                self.assertEqual(guide.read_bytes()[issue["start"]:issue["end"]], target.encode())
                self.assertIn(target, issue["message"])
                self.assertEqual(issue["code"], "broken-link")
        self.assertIn("guides/start.md: bytes", self.check_docs(1).stderr)

    def test_docs_guides(self):
        self.docs_project()
        guide = self.work / "guides/start.md"
        guide.parent.mkdir()
        text = "# Save & spend\n\nUse [the offer](#prices.discount).\n\n</script><img src=x>\n"
        guide.write_text(text)
        args = (self.tool, "docs", self.work)
        docs = json.loads(run(*args, "--json", check=True).stdout)
        self.assertEqual(docs["guides"]["guides/start.md"], text)
        run(*args, check=True)
        site = self.work / ".gilt/docs"
        self.assertIn('href="shop-1.2.3-guide-1.html">Save &amp; spend</a>', (site / "index.html").read_text())
        page = (site / "shop-1.2.3-guide-1.html").read_text()
        self.assertIn('href="shop-1.2.3.html#prices.discount">the offer</a>', page)
        self.assertIn("&lt;/script&gt;&lt;img src=x&gt;", page)
        self.assertNotIn("<img", page)
        guide.unlink()
        guide.symlink_to(self.work / "gilt.json")
        bad = run(*args, "--json")
        self.assertEqual(bad.returncode, 2)
        self.assertIn("guides/start.md", bad.stdout)

    def test_docs_search(self):
        source = self.docs_project()
        other = self.work / "market"
        other.mkdir()
        shutil.copytree(source.parent, other / "src")
        (other / "src/prices.gilt").write_text(source.read_text().replace("Accept up to 50", "Wholesale rebate"))
        manifest = (self.work / "gilt.json").read_text()
        (other / "gilt.json").write_text(manifest.replace("shop", "market").replace("1.2.3", "2.0.0"))
        (other / "guides").mkdir()
        (other / "guides/start.md").write_text("# Orders\n\nUse a voucher.")
        args = (self.tool, "docs", self.work, "--include", other)
        run(*args, check=True)
        self.assertFalse((other / ".gilt/docs").exists())
        site = shutil.copytree(self.work / ".gilt/docs", self.work / "offline")
        index = (site / "index.html").read_text()
        market = (site / "market-2.0.0.html").read_text()
        self.assertIn('href="market-2.0.0.html">market 2.0.0</a>', index)
        self.assertIn('href="shop-1.2.3.html">shop 1.2.3</a>', index)
        for page in [index, market, (site / "market-2.0.0-guide-1.html").read_text()]:
            self.assertIn('type="search"', page)
            self.assertIn('src="search.js"', page)
        queries = ["DISCOUNT", "rebate", "Café", "voucher", "secret", "Private sentinel", "</script>", ""]
        results = json.loads(run("node", "-e",
            "const code = require('fs').readFileSync('search.js', 'utf8');"
            "const search = require('vm').runInNewContext(code + '\\nsearchDocs');"
            "console.log(JSON.stringify(process.argv.slice(1).map(search)))",
            *queries, cwd=site, check=True).stdout)
        shop_hit = {"label": "shop 1.2.3: prices.discount", "href": "shop-1.2.3.html#prices.discount"}
        market_hit = {"label": "market 2.0.0: prices.discount", "href": "market-2.0.0.html#prices.discount"}
        self.assertEqual(results[0], [shop_hit, market_hit])
        self.assertEqual(results[1], [market_hit])
        self.assertEqual([hit["label"] for hit in results[2]], ["shop 1.2.3: prices", "market 2.0.0: prices"])
        self.assertEqual(results[3], [{"label": "market 2.0.0: Orders", "href": "market-2.0.0-guide-1.html"}])
        self.assertEqual(results[4:], [[], [], [shop_hit, market_hit], []])
        self.assertEqual(run(*args, "--include", other).returncode, 2)
        preview = self.work / ".gilt/docs"
        unrelated = preview / "notes.txt"
        unrelated.write_text("Keep this file.")
        previous = {path: path.read_bytes() for path in preview.iterdir()}
        run(*args[:3], "--check", check=True)
        self.assertEqual(previous, {path: path.read_bytes() for path in preview.iterdir()})
        run(*args[:3], check=True)
        self.assertEqual(list(preview.glob("market-*")), [])
        self.assertEqual(unrelated.read_text(), "Keep this file.")

    def test_docs_offline_preview(self):
        source = self.docs_project()
        opener = self.work / "xdg-open"
        opener.write_text('#!/bin/sh\nprintf "%s\\n" "$@" > "$OPENED"\n')
        opener.chmod(0o700)
        env = dict(os.environ, PATH=f"{self.work}:{os.environ['PATH']}", OPENED=str(self.out))
        args = (self.tool, "docs", self.work)
        page = self.work / ".gilt/docs/index.html"
        preview = run(*args, "--open", env=env, check=True)
        self.assertIn(str(page), preview.stdout)
        self.assertEqual(self.out.read_text(), f"{page}\n")
        html = page.read_text()
        for expected in ("shop 1.2.3", "Café prices.", "prices.discount(x: u8) -&gt; u8",
                         "requires (x &lt;= 50)", "ensures (result == x)", "u8: 0..=255",
                         "src/prices.gilt", "Proof verified", "Declared parameter types and requires clauses",
                         "Keep &quot;&lt;script&gt;&quot; &amp; &lt;/script&gt;.", "Accept up to 50."):
            self.assertIn(expected, html)
        self.assertEqual(html.count("</script>"), 1)
        for unexpected in ("<script>", "Private sentinel", "secret"):
            self.assertNotIn(unexpected, html)
        run(*args, env=dict(env, GILT_Z3="missing-z3"), check=True)
        self.assertIn("Proof incomplete", page.read_text())
        self.assertNotIn("Proof verified", page.read_text())
        source.write_text(source.read_text().replace("{x}\n", "{0}\n"))
        run(*args, check=True)
        self.assertIn("Proof failed", page.read_text())
        self.assertIn("Counterexample", page.read_text())
        self.assertNotIn("Proof verified", page.read_text())
        bad = run(*args, "--open", "--json")
        self.assertEqual(bad.returncode, 2)
        self.assertEqual(json.loads(bad.stdout)["status"], "invalid")

    def test_package_source_paths(self):
        source = self.work / "src" / "lookup.gilt"
        source.parent.mkdir()
        source.write_text("fn find(x:Option<u8>)->Option<u8> {x}")
        (self.work / "gilt.json").write_text(json.dumps({
            "edition": 1, "sources": ["src/lookup.gilt"],
            "package": {"name": "shop", "version": "1.0.0",
                        "exports": [{"module": "lookup", "symbols": ["find"]}]},
            "verify": {"contracts": "contracts.json", "proof": "required"}}))
        args = (self.tool, "package", "api", "--json")
        api = json.loads(run(*args, cwd=self.work, check=True).stdout)
        self.assertEqual(api["exports"]["lookup.find"]["file"], "src/lookup.gilt")
        self.assertEqual(api["types"]["Option<u8>"]["variants"], [["None", None], ["Some", "u8"]])
        rejected = run(*args, "old.proof", cwd=self.work)
        self.assertEqual(rejected.returncode, 2)
        self.assertIn("rename", json.loads(rejected.stdout)["diagnostics"][0]["message"])

    def test_package_declaration_errors(self):
        for directory in ("src", "other"):
            (self.work / directory).mkdir()
            (self.work / directory / "prices.gilt").write_text("fn discount(x:u8)->u8 {x}")
        module = {"module": "prices", "symbols": ["discount"]}
        for change, field, reason in [
                ({"name": "../shop"}, "name", "invalid"),
                ({"version": "1.02.0"}, "version", "invalid"),
                ({"version": "1.0.0-beta"}, "version", "invalid"),
                ({"exports": []}, "exports", "expected"),
                ({"exports": [module, module]}, "exports[1].module", "duplicate"),
                ({"exports": [module, dict(module, module="src/prices")]}, "exports[1].module", "duplicate"),
                ({"exports": [dict(module, symbols=["discount", "discount"])]}, "exports[0].symbols[1]", "duplicate"),
                ({"exports": [dict(module, symbols=["missing"])]}, "exports[0].symbols[0]", "unresolved"),
                ({"exports": [dict(module, module="absent")]}, "exports[0].module", "unresolved"),
                ({}, "exports[0].module", "ambiguous")]:
            with self.subTest(change=change):
                package = dict(name="shop", version="1.0.0", exports=[module]) | change
                sources = ["src", "other"] if reason == "ambiguous" else ["src", "."]
                (self.work / "gilt.json").write_text(json.dumps({
                    "edition": 1, "sources": sources, "package": package,
                    "verify": {"contracts": "contracts.json", "proof": "required"}}))
                args = (self.tool, "package", "api")
                result = run(*args, "--json", cwd=self.work)
                self.assertEqual(result.returncode, 2, result)
                issue, = json.loads(result.stdout)["diagnostics"]
                self.assertEqual((issue["file"], issue["field"]), ("gilt.json", "package." + field))
                self.assertIn(reason, issue["message"])
                plain = run(*args, cwd=self.work)
                self.assertEqual(plain.returncode, 2)
                self.assertIn("gilt.json: package." + field, plain.stderr)

    def test_installed_application_starters(self):
        for name in ("counter", "checklist", "catalog"):
            project = self.work / name
            command = (self.tool, "init", name, "--app", name)
            run(*command, cwd=self.work, check=True)
            example = ROOT / "examples" / name
            for path in ("gilt.json", "contracts.json", "src/main.gilt"):
                self.assertEqual((project / path).read_bytes(), (example / path).read_bytes())
            if name == "catalog":
                for path in ("results.json", "search.gilt", "search.contracts.json"):
                    self.assertEqual((project / path).read_bytes(), (example / path).read_bytes())
            run(self.tool, "replay", name, cwd=self.work, check=True)
            source = project / "src/main.gilt"
            source.write_text("keep my changes")
            self.assertEqual(run(*command, cwd=self.work).returncode, 2)
            self.assertEqual(source.read_text(), "keep my changes")
        bad = run(self.tool, "init", "bad", "--app", "unknown", cwd=self.work)
        self.assertEqual(bad.returncode, 2)
        self.assertIn("counter", bad.stderr)
        self.assertFalse((self.work / "bad").exists())

    def test_application_target_refusals(self):
        project = self.work / "counter"
        run(self.tool, "init", project, "--app", "counter", check=True)
        for target in ("wasm", "all"):
            result = run(self.tool, "build", project, "--target", target, "--out", self.out, "--json")
            self.assertEqual(result.returncode, 2)
            issue, = json.loads(result.stdout)["diagnostics"]
            self.assertEqual(issue["message"], f"unsupported application target: {target}")
            self.assertFalse(self.out.exists())

    def test_reference_refuses_application_projects(self):
        reference = self.reference()
        for target in ("native", "web"):
            result = run(reference, "--cli-version", "2", "build", ROOT / "examples/counter",
                         "--target", target, "--out", self.out, "--json")
            self.assertEqual(result.returncode, 2)
            issue, = json.loads(result.stdout)["results"]
            self.assertIn("unknown field `application`", issue["detail"])
            self.assertFalse(self.out.exists())

    def test_application_replay(self):
        project = ROOT / "examples/counter"
        result = run(self.tool, "replay", project, "increment", "increment", check=True)
        frames = list(map(json.loads, result.stdout.splitlines()))
        self.assertEqual(frames, [
            {"state": value, "view": [
                {"id": "count", "role": "text", "text": str(value)},
                {"id": "increment", "role": "button", "name": "Increment"},
            ]} for value in (0, 1, 2)
        ])
        run(self.tool, "check", project, check=True)
        run(self.tool, "verify", project, check=True)
        run(self.tool, "init", cwd=self.work, check=True)
        run(self.tool, "check", cwd=self.work, check=True)
        rejected = run(self.tool, "replay", self.work)
        self.assertEqual(rejected.returncode, 2, rejected)
        self.assertIn("application entry", rejected.stderr)

    @unittest.skipUnless(shutil.which("pkg-config") and
                         run("pkg-config", "--exists", "gtk4").returncode == 0,
                         "requires GTK 4 development files")
    def test_native_application_needs_a_graphical_session(self):
        run(self.tool, "build", ROOT / "examples/counter", "--target", "native",
            "--out", self.out, check=True)
        result = run(self.out / "program", env={"GDK_BACKEND": "x11"})
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("display", result.stderr)
        self.assertIn("graphical session", result.stderr)

    @unittest.skipUnless(shutil.which("pkg-config") and
                         run("pkg-config", "--exists", "gtk4").returncode == 0,
                         "requires GTK 4 development files")
    def test_application_build_pair(self):
        project = self.work / "counter"
        run(self.tool, "init", project, "--app", "counter", check=True)
        result = run(self.tool, "build", project, *NATIVE_WEB, "--out", self.out, "--json", check=True)
        report = json.loads(result.stdout)
        self.assertEqual(report, json.loads((self.out / "build.json").read_text()))
        self.assertEqual(report["source_sha256"], hashlib.sha256((project / "src/main.gilt").read_bytes()).hexdigest())
        self.assertEqual(report["compiler"]["sha256"], hashlib.sha256(self.tool.read_bytes()).hexdigest())
        self.assertEqual(report["source_proof"]["status"], "passed")
        self.assertEqual(report["targets"], [
            {"target": "native", "required_services": ["gtk4"], "limits": {"messages_per_activation": 65536}},
            {"target": "web", "required_services": ["dom"], "limits": {"messages_per_activation": 65536}},
        ])
        for target in report["targets"]:
            name = target["target"]
            out = self.work / name
            run(self.tool, "build", project, "--target", name, "--out", out, check=True)
            self.assertEqual(json.loads((out / "build.json").read_text()), dict(report, targets=[target]))
            for path in out.iterdir():
                if path.name != "build.json":
                    self.assertEqual((self.out / name / path.name).read_bytes(), path.read_bytes())

        def contents():
            return {p.relative_to(self.out): p.read_bytes() for p in self.out.rglob("*") if p.is_file()}

        before = contents()
        source = project / "src/main.gilt"
        source.write_text("import std.v1.file;\n" + source.read_text())
        rejected = run(self.tool, "build", project, *NATIVE_WEB, "--out", self.out, "--json")
        self.assertEqual(rejected.returncode, 2)
        self.assertEqual(json.loads(rejected.stdout)["diagnostics"][0]["code"], "runtime-target")
        self.assertEqual(contents(), before)

    def test_application_failed_second_target(self):
        project = ROOT / "examples/counter"
        for cc in ("/bin/false", "/bin/true"):
            result = run(self.tool, "build", project, "--target", "web", "--target", "native",
                         "--out", self.out, env=dict(os.environ, CC=cc))
            self.assertNotEqual(result.returncode, 0)
            self.assertFalse(self.out.exists())
            self.assertEqual(list(self.work.glob(".gilt-*")), [])

    def test_application_target_diagnostics_before_publication(self):
        project = shutil.copytree(ROOT / "examples/counter", self.work / "project")
        source = project / "src/main.gilt"
        original = source.read_text()
        for text, expression, reason in [
            ("// café\nimport std.v1.file;\n" + original, "std.v1.file", "web"),
            ("import std.v1.file;\n" + original + "\nprogram { bytes data[8]; let r = file.read(1,data,8); }",
             "file.read", "web"),
            (original.replace("-> u8\n    ensures (result == 1);\n{\n    1", "-> bool { true"),
             "true", "button_increment"),
            ("// café\n" + original + "\nfn switch_extra(state: u16) -> u8 { 42 }\n",
             "42", "missing function checked_extra"),
            (original + "\nfn progress_extra(state: u16) -> u8 { 42 }\n",
             "42", "missing function maximum_extra"),
            (original + "\nfn list_extra(state: u16, key: u64, contains: bool) -> bool { true }\n",
             "true", "missing function status_extra"),
            (original + "\nfn field_query(state: u16) -> bool { false }\n",
             "false", "expected one field_ and one submit_ control"),
        ]:
            source.write_text(text)
            start = text.encode().index(expression.encode())
            end = start + len(expression)
            for targets in (("--target", "web"), NATIVE_WEB):
                command = (self.tool, "build", project, *targets, "--out", self.out)
                result = run(*command)
                self.assertEqual(result.returncode, 2, result)
                self.assertIn(f"{source}: bytes {start}..{end}", result.stderr)
                self.assertIn(reason, result.stderr)
                result = run(*command, "--json")
                self.assertEqual(result.returncode, 2, result)
                issue, = json.loads(result.stdout)["diagnostics"]
                self.assertEqual((issue["file"], issue["start"], issue["end"]), (str(source), start, end))
                self.assertIn(reason, issue["message"])
                self.assertFalse(self.out.exists())

    def test_release_checklist(self):
        project = ROOT / "examples/checklist"
        switches = ["checks__tests_passed", "checks__docs_updated",
                    "checks__changes_reviewed", "checks__build_signed"]
        masks = [0, 1, 3, 2, 6, 7, 5, 4, 12, 13, 9, 8, 10, 11, 15, 14, 15]
        actions = ["publish"]
        for before, after in zip(masks, masks[1:]):
            actions.append(switches[(before ^ after).bit_length() - 1])
            if after == 15:
                actions.append("publish")
        result = run(self.tool, "replay", project, *actions, check=True)
        frames = list(map(json.loads, result.stdout.splitlines()))
        expected = [(mask, published) for mask in masks
                    for published in ([False, True] if mask == 15 else [False])]
        for frame, (mask, published) in zip(frames, expected, strict=True):
            view = {node["id"]: node for node in frame["view"]}
            self.assertEqual([view[key]["checked"] for key in switches],
                             [bool(mask & bit) for bit in (1, 2, 4, 8)])
            self.assertEqual(view["release__complete"]["value"], mask.bit_count())
            self.assertEqual(view["release__complete"]["max"], 4)
            self.assertEqual(view["publish"]["enabled"], mask == 15)
            self.assertEqual(view["published"]["visible"], published)

    def test_application_duplicate_sibling_preserves_output(self):
        project = shutil.copytree(ROOT / "examples/checklist", self.work / "project")
        src = project / "src/main.gilt"
        run(self.tool, "build", project, "--target", "web", "--out", self.out, check=True)
        previous = {p.name: p.read_bytes() for p in self.out.iterdir()}
        with src.open("a") as source:
            source.write("\nfn button_checks__tests_passed(state: u8) -> u8 { 2 }\n")
        failed = run(self.tool, "replay", project)
        self.assertEqual(failed.returncode, 2)
        self.assertIn("duplicate control checks__tests_passed", failed.stderr)
        self.assertFalse(failed.stdout)
        failed = run(self.tool, "build", project, "--target", "web", "--out", self.out)
        self.assertNotEqual(failed.returncode, 0)
        self.assertEqual(previous, {p.name: p.read_bytes() for p in self.out.iterdir()})

    def test_application_rejects_bad_switch_state(self):
        project = shutil.copytree(ROOT / "examples/checklist", self.work / "project")
        src = project / "src/main.gilt"
        with src.open("a") as source:
            source.write("\nfn switch_extra(state: u8) -> u8 { 4 }\n"
                         "fn checked_extra(state: u8) -> u8 { 123 }\n")
        failed = run(self.tool, "replay", project)
        self.assertEqual(failed.returncode, 2)
        self.assertIn("123: expected checked_extra(u8) -> bool", failed.stderr)
        self.assertFalse(failed.stdout)

    def test_local_catalog(self):
        project = ROOT / "examples/catalog"
        result = run(self.tool, "replay", project, "query=東京", "query=missing", "query=", check=True)
        views = [json.loads(line)["view"] for line in result.stdout.splitlines()]
        self.assertEqual([view[-1]["status"] for view in views],
                         ["Enter a title or leave it blank to see all books.",
                          "Books matching 東京", "No books match missing.", "All books"])
        self.assertEqual(views[1][0]["value"], "東京")
        self.assertEqual(views[1][-1]["rows"], [
            {"id": "9007199254740993", "title": "東京 <Tokyo> & its gardens",
             "href": "https://en.wikipedia.org/wiki/Gardens_of_Tokyo"}])
        self.assertEqual(views[2][-1]["rows"], [])
        self.assertGreater(len(views[3][-1]["rows"]), 5)

    def test_live_catalog(self):
        from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
        from threading import Thread
        from urllib.parse import parse_qs, urlsplit

        project = self.work / "project"
        run(self.tool, "init", project, "--app", "catalog", cwd=self.work, check=True)
        path = project / "results.json"
        data = json.loads(path.read_text())
        query = "東京 & e\u0301? <a>"
        row = {"id": "18446744073709551615", "title": "<b> & $&", "href": "https://example.org/"}
        requests = []

        class Service(BaseHTTPRequestHandler):
            def do_GET(self):
                url = urlsplit(self.path)
                term = parse_qs(url.query)["query"][0]
                requests.append((url.path, term))
                self.send_response(302 if term == "redirect" else 200)
                if term == "redirect":
                    self.send_header("Location", "/other?query=blocked")
                self.end_headers()
                rows = {query: [row], "invalid": [dict(row, id=1)], "large": [dict(row, title="x"*512)],
                        "many": [row, dict(row, id="1")]}.get(term, [])
                self.wfile.write(json.dumps({"rows": rows}).encode())

        with ThreadingHTTPServer(("127.0.0.1", 0), Service) as server:
            data["service"] = {"url": f"http://127.0.0.1:{server.server_port}/search",
                               "maxBytes": 512, "maxRows": 1, "timeoutMs": 3000}
            path.write_text(json.dumps(data))
            Thread(target=server.serve_forever, daemon=True).start()
            try:
                terms = [query, "invalid", "large", "many", "redirect", "missing"]
                result = run(self.tool, "replay", project, *(f"query={q}" for q in terms), check=True)
            finally:
                server.shutdown()
        self.assertEqual(requests, [("/search", q) for q in terms])
        lists = [json.loads(line)["view"][-1] for line in result.stdout.splitlines()]
        self.assertEqual([frame["rows"] for frame in lists], [[], []] + [[row]] * 10 + [[]])
        for frame in lists[4:-2:2]:
            self.assertTrue(frame["failed"])
            self.assertTrue(frame["status"].endswith(f"Books matching {query}"))
        self.assertEqual([frame["status"] for frame in lists[1:3] + lists[-2:]], [
            f"Searching for {query}.", f"Books matching {query}",
            f"Searching for missing. Books matching {query}", "No books match missing."])
        build = run(self.tool, "build", project, "--target", "web", "--out", self.out, "--json", check=True)
        report = json.loads(build.stdout)
        self.assertEqual(report["search_proof"]["status"], "passed")
        self.assertEqual(report["search_proof"]["source_sha256"],
                         hashlib.sha256((project / "search.gilt").read_bytes()).hexdigest())
        self.assertEqual(report["targets"][0]["limits"]["http"], data["service"])
        self.assertEqual(report["targets"][0]["limits"]["preference_bytes"], 1)
        self.assertEqual(report["targets"][0]["required_services"],
                         ["dom", "localStorage", "fetch", "jsonDecoder", "performance.now", "AbortController", "setTimeout"])
        run("node", ROOT / "examples/catalog/check-search.mjs", self.out / "application.mjs", check=True)

    def test_live_catalog_rejects_bad_service_or_policy(self):
        project = shutil.copytree(ROOT / "examples/catalog", self.work / "project")
        path = project / "results.json"
        data = json.loads(path.read_text())
        service = dict(url="https://example.org/search", maxRows=1, maxBytes=512, timeoutMs=1000)
        for invalid in [dict(url="http://example.org/search"), dict(url="http://127.0.0.1:9@other/"),
                        dict(url="https://example.org/search?redirect=x"), dict(maxBytes=0),
                        dict(maxRows=1025), dict(timeoutMs=60001)]:
            path.write_text(json.dumps(dict(data, service=service | invalid)))
            result = run(self.tool, "build", project, "--target", "web", "--out", self.out)
            self.assertEqual(result.returncode, 2, result)
            self.assertIn("results.json", result.stderr)
            self.assertIn("service." + next(iter(invalid)), result.stderr)
            self.assertFalse(self.out.exists())
        path.write_text(json.dumps(dict(data, service=service)))
        policy = project / "search.gilt"
        original = policy.read_text()
        build = [self.tool, "build", project, "--target", "web", "--out", self.out]
        run(*build, check=True)
        before = {p.name: p.read_bytes() for p in self.out.iterdir()}

        def rejected(status, code, **kwargs):
            result = run(*build, "--json", **kwargs)
            report = json.loads(result.stdout)
            self.assertEqual((result.returncode, report["status"]), (code, status), report)
            issue = report["diagnostics"][0]
            human = run(*build, **kwargs)
            self.assertEqual(human.returncode, code)
            self.assertIn(issue["message"], human.stderr)
            self.assertEqual({p.name: p.read_bytes() for p in self.out.iterdir()}, before)
            return issue, human.stderr

        policy.write_text("import std.v1.file;\n" + original)
        issue, _ = rejected("failed", 2)
        self.assertEqual((issue["file"], issue["start"]), (str(policy), 7))
        policy.write_text(original.replace("active && ticket == epoch", "ticket == epoch"))
        issue, human = rejected("failed", 1)
        self.assertEqual(issue["source"], str(policy))
        self.assertEqual(issue["counterexample"], {"active": "0", "epoch": "0", "ticket": "0"})
        self.assertIn("active=0", human)
        self.assertEqual(policy.read_bytes()[issue["start"]:issue["end"]].decode(), issue["expression"])
        policy.write_text(original)
        solver = self.work / "solver"
        solver.write_text('#!/bin/sh\nif [ "$1" = -version ]; then echo "Z3 version fixture"; else exit 124; fi\n')
        solver.chmod(0o700)
        issue, _ = rejected("incomplete", 2, env=dict(os.environ, GILT_Z3=str(solver)))
        self.assertIn("timeout", issue["message"])
        policy.write_text(original.replace("active && ticket == epoch", "true")
                          .replace("result == (active && (ticket == epoch))", "true")
                          .replace("active && !publish(epoch, active, ticket)", "active && ticket != epoch"))
        baseline = project / "search.contracts.json"
        baseline.write_text(baseline.read_text().replace("(result == (active && (ticket == epoch)))", "true"))
        issue, _ = rejected("failed", 2)
        self.assertIn("reviewed", issue["message"])

    def test_application_source_counterexample(self):
        project = shutil.copytree(ROOT / "examples/counter", self.work / "project")
        source = project / "src/main.gilt"
        source.write_text(source.read_text().replace("    1\n", "    2\n"))
        build = [self.tool, "build", project, "--target", "web", "--out", self.out]
        result = run(*build, "--json")
        self.assertEqual(result.returncode, 1)
        issue, = json.loads(result.stdout)["diagnostics"]
        self.assertEqual(issue["counterexample"], {"count": "0"})
        self.assertEqual(issue["expression"], "(result == 1)")
        self.assertIn("count=0", run(*build).stderr)

    def test_application_receipt_tracks_data(self):
        project = shutil.copytree(ROOT / "examples/catalog", self.work / "project")
        data = project / "results.json"
        receipts = []
        for i in range(2):
            out = self.work / str(i)
            result = run(self.tool, "build", project, "--target", "web", "--out", out, "--json", check=True)
            report = json.loads(result.stdout)
            self.assertEqual(report, json.loads((out / "build.json").read_text()))
            for name in ("gilt.json", "results.json", "contracts.json", "src/main.gilt"):
                self.assertEqual(report["inputs"][name], hashlib.sha256((project / name).read_bytes()).hexdigest())
            for name in ("application.mjs", "application-web.mjs", "pure", "scalar.mjs"):
                self.assertEqual(report["compiler"]["components"][name],
                                 hashlib.sha256((self.tool.parent / name).read_bytes()).hexdigest())
            receipts.append(report)
            data.write_text(data.read_text().replace("Café de Flore", "Montmartre"))
        self.assertNotEqual(*receipts)

    def test_catalog_compact_view_preserves_search(self):
        project = ROOT / "examples/catalog"
        result = run(self.tool, "replay", project, "query=東京", "compact_view",
                     "query=", "compact_view", check=True)
        views = [json.loads(line)["view"] for line in result.stdout.splitlines()]
        self.assertEqual([view[-1]["compact"] for view in views], [False, False, True, True, False])
        self.assertEqual(views[1][-1]["rows"], views[2][-1]["rows"])
        self.assertEqual(views[2][-1]["status"], "Books matching 東京")
        self.assertEqual(views[4][-1]["status"], "All books")

    def test_catalog_preference_requires_a_local_name_and_switch(self):
        project = shutil.copytree(ROOT / "examples/catalog", self.work / "project")
        path = project / "results.json"
        original = path.read_text()
        for key, value, diagnostic in [
            ("preferences", "../other", "app identifier"),
            ("compact", "search", "expected a switch"),
        ]:
            with self.subTest(key=key):
                path.write_text(json.dumps({**json.loads(original), key: value}))
                result = run(self.tool, "replay", project)
                self.assertEqual(result.returncode, 2, result)
                self.assertIn(diagnostic, result.stderr)

    def test_catalog_server(self):
        project = ROOT / "examples/catalog"
        result = run(self.tool, "build", project, "--target", "server",
                     "--out", self.out, "--json", check=True)
        self.assertEqual(json.loads(result.stdout)["targets"][0]["required_services"], ["node:http"])
        run("node", ROOT / "tests/catalog-server.mjs", self.out, check=True)
        web = self.work / "web"
        run(self.tool, "build", project, "--target", "web", "--out", web, check=True)
        for asset in ("index.html", "style.css", "application.mjs", "start.mjs"):
            self.assertEqual((self.out / asset).read_bytes(), (web / asset).read_bytes())

    def test_live_catalog_server(self):
        project = shutil.copytree(ROOT / "examples/catalog", self.work / "project")
        run("node", ROOT / "tests/live-catalog-server.mjs", self.tool, project, self.out, check=True)

    def test_server_requires_a_handler(self):
        result = run(self.tool, "build", ROOT / "examples/counter", "--target", "web",
                     "--target", "server", "--out", self.out)
        self.assertEqual(result.returncode, 2)
        self.assertIn("missing function http_status", result.stderr)
        self.assertFalse(self.out.exists())

    def test_application_rejects_invalid_rows_before_mount(self):
        project = shutil.copytree(ROOT / "examples/catalog", self.work / "project")
        path = project / "results.json"
        original = path.read_text()
        for key, value, diagnostic in [
            ("id", "9007199254740993", "duplicate row"),
            ("id", "18446744073709551616", "unsigned 64-bit"),
            ("href", "javascript:alert(1)", "HTTP or HTTPS"),
        ]:
            with self.subTest(value=value):
                data = json.loads(original)
                data["rows"][1][key] = value
                path.write_text(json.dumps(data))
                result = run(self.tool, "replay", project)
                self.assertEqual(result.returncode, 2, result)
                self.assertEqual(result.stdout, "")
                self.assertIn(diagnostic, result.stderr)
                self.assertIn(f"rows[1].{key}", result.stderr)
                self.assertIn(value, result.stderr)
        path.write_text(json.dumps(dict(json.loads(original), rows=[None])))
        result = run(self.tool, "build", project, "--target", "web", "--out", self.out, "--json")
        self.assertIn("rows[0]=null", json.loads(result.stdout)["diagnostics"][0]["message"])

    def test_application_commits_before_immediate_effect(self):
        project = shutil.copytree(ROOT / "examples/counter", self.work / "project")
        (project / "src/main.gilt").write_text("""
fn initial() -> u8 { 4 }
fn update(state: u8, message: u8) -> u8 { message }
fn effect(state: u8, message: u8) -> Option<u8> {
    if ((state == 4) && (message == 7)) { Some(3) } else { None }
}
fn text_score(state: u8) -> u8 { (state + 10) }
fn button_play(state: u8) -> u8 { if (state == 3) { 9 } else { 7 } }
""")
        result = run(self.tool, "replay", project, "play", "play", check=True)
        frames = list(map(json.loads, result.stdout.splitlines()))
        self.assertEqual([(frame["state"], frame["view"][0]["text"]) for frame in frames],
                         [(4, "14"), (7, "17"), (3, "13"), (9, "19")])

    def test_application_rejects_bad_bindings_before_mount(self):
        project = shutil.copytree(ROOT / "examples/counter", self.work / "project")
        source = project / "src/main.gilt"
        original = source.read_text()
        for expression, returns, name in [
            ("true", "bool", "button_increment"),
            ("Some(1)", "Option<u8>", "text_count"),
            ("false", "u8", "button_increment"),
        ]:
            with self.subTest(expression=expression):
                text = "// café\n" + original
                start = text.index(" -> ", text.index("fn " + name))
                text = text[:start] + f" -> {returns} {{ {expression} " + text[text.index("}", start):]
                source.write_text(text)
                offset = text.encode().index(expression.encode(), start)
                result = run(self.tool, "replay", project)
                self.assertEqual(result.returncode, 2, result)
                self.assertEqual(result.stdout, "")
                self.assertIn(f"{source}: bytes {offset}..{offset+len(expression)}", result.stderr)
                self.assertIn(expression, result.stderr)

    def assert_legacy_rejected(self, path, *args):
        result = run(self.tool, *args, cwd=self.work)
        self.assertEqual(result.returncode, 2, result)
        if "--jsonl" in args:
            rows = list(map(json.loads, result.stdout.splitlines()))
            self.assertEqual(rows[-1]["exit"], 2)
            self.assertEqual(len(rows), 2)
            self.assertEqual(rows[0]["result"]["status"], "error")
            message = rows[0]["result"]["detail"]
        elif "--json" in args:
            report = json.loads(result.stdout)
            self.assertEqual(report["status"], "invalid")
            error, = report.get("diagnostics") or report["results"]
            message = error.get("message") or error["detail"]
        else:
            message = result.stderr + result.stdout
        self.assertIn(str(path), message)
        self.assertIn("rename", message)
        self.assertIn(".gilt", message)
        self.assertFalse(self.out.exists())

    def test_legacy_source_arguments(self):
        old = 'broken "ä".proof'
        original = "fn bad()->u8 ensures result==1; {0}"
        (self.work / old).write_text(original)
        for args in [
                ("fmt", old), ("samples", old), ("baseline", old, "--out", self.out),
                ("runtime", old, "--out", self.out),
                ("runtime", self.source, "--verify", "--baseline", old),
                ("prove", old, "--json"), ("prove", self.source, "--baseline", old),
                ("prove", self.source, "--modular", "--recheck", old, "--json"),
                ("build", old, "--baseline", self.trusted, "--out", self.out),
                ("build", self.source, "--baseline", old, "--out", self.out, "--json"),
                ("build", "--source", old, "--out", self.out, "--json"),
                ("obligation", old, "--function", "bad", "--baseline", "a.json", "--replay", "b.json", "--json"),
                ("preview", old, "--function", "bad", "--baseline", "a.json", "--expect", "0" * 64,
                 "--body", "0", "--json")]:
            with self.subTest(args=args):
                self.assert_legacy_rejected(old, *args)
        self.assertEqual((self.work / old).read_text(), original)

    def test_legacy_sources_with_embedded_newlines(self):
        old = "old\nname.proof"
        original = "fn answer()->u8{42}"
        (self.work / old).write_text(original)
        for args in [
                ("fmt", old), ("samples", old), ("prove", old, "--json"),
                ("prove", self.source, "--baseline", old, "--json"),
                ("prove", self.source, "--modular", "--recheck", old, "--json"),
                ("build", "--source", old, "--out", self.out, "--json"),
                ("runtime", self.source, "--verify", "--baseline", old)]:
            with self.subTest(args=args):
                self.assert_legacy_rejected(old, *args)
        self.assertEqual((self.work / old).read_text(), original)
        current = "old.proof\nname.gilt"
        (self.work / current).write_text(original)
        run(self.tool, "fmt", current, cwd=self.work, check=True)
        self.assertIn("fn answer() -> u8", (self.work / current).read_text())
        with (self.work / current).open("a") as source:
            source.write("\ntest correct { answer() == 42 }\n")
        samples = run(self.tool, "samples", current, cwd=self.work, check=True)
        self.assertIn("examples passed: 1", samples.stdout)

    def test_legacy_suffix_on_non_source_arguments(self):
        run(self.tool, "init", cwd=self.work, check=True)
        run(self.tool, "check", "--json", cwd=self.work, check=True)
        filtered = run(self.tool, "test", "--list", "--filter", "verify.proof", cwd=self.work)
        self.assertEqual(filtered.returncode, 1)
        self.assertIn("no matching workloads", filtered.stdout)
        destination = self.work / "output.proof"
        run(self.tool, "baseline", "src/main.gilt", "--out", destination, cwd=self.work, check=True)
        self.assertIn("matches_byte", json.loads(destination.read_text())["functions"])

    def test_legacy_project_sources(self):
        run(self.tool, "init", cwd=self.work, check=True)
        old = "src/z.proof"
        (self.work / old).write_text("test broken { false }")
        for cmd in ("check", "test", "verify"):
            for selection in [(old,), ("--edition", "1", old), ()]:
                for mode in [(), ("--json",), ("--jsonl",)]:
                    with self.subTest(cmd=cmd, selection=selection, mode=mode):
                        self.assert_legacy_rejected(old, cmd, *selection, *mode)
        self.assertFalse((self.work / ".gilt/failed.json").exists())
        self.assert_legacy_rejected(old, "build", "--source", "src/main.gilt", "--out", self.out, "--json")
        (self.work / "src/main.gilt").unlink()
        for mode in [(), ("--json",), ("--jsonl",)]:
            self.assert_legacy_rejected(old, "check", *mode)

    def test_contract_path_cannot_hide_legacy_source(self):
        run(self.tool, "init", cwd=self.work, check=True)
        manifest = self.work / "gilt.json"
        config = json.loads(manifest.read_text())
        old = "src/bad.proof"
        config["verify"]["contracts"] = old
        manifest.write_text(json.dumps(config))
        for content in ("test broken { false }", "[]", '{"broken":}', '{"n":01}', '{"n":1e}'):
            (self.work / old).write_text(content)
            for cmd in ("check", "test"):
                with self.subTest(content=content, cmd=cmd):
                    self.assert_legacy_rejected(old, cmd, "--json")
        (self.work / old).write_text(r'{"values":[true,false,null,-2.5e+3,"a\nb","\ud83d\udce6"]}')
        for cmd in ("check", "test"):
            run(self.tool, cmd, "--json", cwd=self.work, check=True)

    def test_contract_map_relative_paths(self):
        run(self.tool, "init", cwd=self.work, check=True)
        manifest = self.work / "gilt.json"
        config = json.loads(manifest.read_text())
        old = "src/review.proof"
        (self.work / config["verify"]["contracts"]).rename(self.work / old)
        for path in ("./src/review.proof", "src//review.proof", "src/./review.proof"):
            config["verify"]["contracts"] = path
            manifest.write_text(json.dumps(config))
            for cmd in ("check", "test", "verify"):
                with self.subTest(path=path, cmd=cmd):
                    run(self.tool, cmd, "--json", cwd=self.work, check=True)
        for path in ("src/../src/review.proof", "/src/review.proof"):
            config["verify"]["contracts"] = path
            manifest.write_text(json.dumps(config))
            self.assert_legacy_rejected(old, "check", "--json")
            self.assertEqual(run(self.tool, "verify", "--json", cwd=self.work).returncode, 2)

    def test_contract_map_inside_source_directory(self):
        run(self.tool, "init", cwd=self.work, check=True)
        manifest = self.work / "gilt.json"
        config = json.loads(manifest.read_text())
        old = "src/review.proof"
        contracts = (self.work / config["verify"]["contracts"]).rename(self.work / old)
        config["verify"]["contracts"] = old
        manifest.write_text(json.dumps(config))
        for cmd in ("check", "test", "verify"):
            with self.subTest(cmd=cmd):
                run(self.tool, cmd, "--json", cwd=self.work, check=True)
                self.assert_legacy_rejected(old, cmd, old, "--json")
        self.assert_legacy_rejected(old, "build", "--source", old, "--out", self.out, "--json")
        run(self.tool, "build", "--source", "src/main.gilt", "--out", self.out,
            "--json", cwd=self.work, check=True)
        shutil.rmtree(self.out)
        other = self.work / "tests/review.proof"
        other.write_bytes(contracts.read_bytes())
        self.assert_legacy_rejected("tests/review.proof", "check", "--json")
        other.unlink()
        contracts.write_text(json.dumps({old: {}}))
        self.assert_legacy_rejected(old, "verify", "--jsonl")
        self.assert_legacy_rejected(old, "build", "--source", "src/main.gilt", "--out", self.out, "--json")

    def test_legacy_manifest_paths(self):
        run(self.tool, "init", cwd=self.work, check=True)
        manifest = self.work / "gilt.json"
        original = manifest.read_text()
        old = "missing.proof"
        for key in ("sources", "benchmarks", "key", "value", "application"):
            config = json.loads(original)
            if key in config:
                config[key].append(old)
            elif key == "application":
                config[key] = old
            elif key == "key":
                config["verify"]["examples"][old] = "expected.gilt"
            else:
                config["verify"]["examples"]["src/main.gilt"] = old
            manifest.write_text(json.dumps(config))
            with self.subTest(key=key):
                self.assert_legacy_rejected(old, "check", "--json")
        manifest.write_text(original)
        contracts = self.work / json.loads(original)["verify"]["contracts"]
        contracts.write_text(json.dumps({old: {}}))
        self.assert_legacy_rejected(old, "verify", "--jsonl")

    def test_legacy_workspace_paths(self):
        old = "missing.proof"
        modules = self.work / "modules.json"
        modules.write_text(json.dumps([{"file": old, "imports": []}]))
        self.assert_legacy_rejected(old, "workspace", modules)
        self.source.write_text("fn keep(x:u8)->u8 {x}")
        baseline = self.work / "trusted.json"
        run(self.tool, "baseline", self.source, "--out", baseline, check=True)
        digest = hashlib.sha256(self.source.read_bytes()).hexdigest()
        self.assert_legacy_rejected(old, "preview", self.source, "--function", "keep",
                                    "--baseline", baseline, "--expect", digest,
                                    "--workspace", modules, "--body", "x", "--json")

    def test_installed_editor(self):
        uri = self.work.as_uri() + "/café📦.gilt"
        incomplete = '// café 📦 "text"\nfn answer() -> u8 {'
        repaired = incomplete + " 42 }"

        def session(broken, encoding=None):
            wire_uri = json.dumps(uri, ensure_ascii=encoding is not None)
            alternate_uri = json.dumps(uri, ensure_ascii=encoding is None).replace("/", r"\/")
            with subprocess.Popen([self.tool, "lsp"], cwd=self.work, env={"PATH": ""} if encoding else None,
                                  stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                  stderr=subprocess.PIPE, bufsize=0) as server:
                def send(method, params=None, request=None, *, escape_uri=False):
                    message = dict(jsonrpc="2.0", method=method, params=params)
                    if request is not None:
                        message["id"] = request
                    body = json.dumps(message, ensure_ascii=encoding is not None)
                    if broken:
                        if '"range"' in body:
                            body = body.replace('"range"', r'"r\u0061nge"')
                        else:
                            body = body.replace('"method"', r'"meth\u006Fd"')
                            body = body.replace('"textDocument/', r'"textDocument\/')
                            body = body.replace('"version"', r'"v\u0065rsion"')
                            body = body.replace('"utf-16"', r'"utf-\u00316"')
                    if escape_uri:
                        body = body.replace(wire_uri, alternate_uri)
                    send_frame(body.encode())

                def send_frame(body):
                    header = f"Content-Length: {len(body)}\r\n\r\n".encode()
                    for part in (header[:4], header[4:-1], header[-1:], body[:7], body[7:]):
                        server.stdin.write(part)

                def receive(*, escaped_uri=False):
                    def read(n):
                        data = bytearray()
                        while len(data) < n:
                            self.assertTrue(select.select([server.stdout], [], [], 5)[0],
                                            "language server did not reply")
                            chunk = server.stdout.read(n - len(data))
                            self.assertTrue(chunk, "language server closed stdout")
                            data.extend(chunk)
                        return data

                    header = bytearray()
                    while not header.endswith(b"\r\n\r\n"):
                        header.extend(read(1))
                    self.assertTrue(header.startswith(b"Content-Length: "))
                    body = read(int(header.split(b":")[1]))
                    if escaped_uri:
                        self.assertIn(alternate_uri.encode(), body)
                    reply = json.loads(body)
                    self.assertEqual(reply["jsonrpc"], "2.0")
                    return reply

                try:
                    capabilities = {"general": {"positionEncodings": [encoding]}} if encoding else {}
                    if encoding == "utf-16":
                        capabilities["general"]["positionEncodings"].append("utf-8")
                        capabilities["workspace"] = dict(workspaceEdit=dict(
                            documentChanges=True, failureHandling="textOnlyTransactional"))
                    send("initialize", {"capabilities": capabilities}, "one")
                    reply = receive()
                    self.assertEqual(reply["id"], "one")
                    self.assertEqual(reply["result"]["serverInfo"]["name"], "gilt")
                    caps = reply["result"]["capabilities"]
                    self.assertEqual(caps["positionEncoding"], encoding or "utf-16")
                    self.assertEqual(caps["textDocumentSync"], {"openClose": True, "change": 1})
                    send("initialized", {})
                    document = dict(uri=uri, version=-2147483648 if broken else 2, languageId="gilt",
                                    text=incomplete if broken else repaired)
                    send("textDocument/didOpen", {"textDocument": document})
                    if broken:
                        failure = receive()
                        self.assertEqual(failure["method"], "textDocument/publishDiagnostics")
                        params = failure["params"]
                        self.assertEqual((params["uri"], params["version"]), (uri, -2147483648))
                        error, = params["diagnostics"]
                        self.assertEqual(error["code"], "syntax")
                        point = {"line": 1, "character": 19}
                        self.assertEqual(error["range"], {"start": point, "end": point})
                        self.assertEqual(error["message"], "expected expression")
                        end = len(incomplete.encode())
                        self.assertEqual(error["data"], dict(start=end, end=end, code="syntax",
                                                             message="expected expression"))
                        if encoding == "utf-16":
                            invalid = dict(jsonrpc="2.0", method="textDocument/didChange",
                                           params=dict(textDocument=dict(uri=uri, version=10),
                                                       contentChanges=[dict(text=repaired)]))
                            body = json.dumps(invalid).encode()
                            for malformed in (body[:-1], body.replace(b"42 }", br"\q }"),
                                              body.replace(b"42 }", b"\xff }")):
                                send_frame(malformed)
                                reply = receive()
                                self.assertIsNone(reply["id"])
                                self.assertEqual(reply["error"]["code"], -32700)
                            send("textDocument/formatting", dict(textDocument=dict(uri=uri)), 7)
                            self.assertEqual(receive()["error"]["code"], -32603)
                        send("textDocument/didChange", {
                            "textDocument": {"uri": uri, "version": -1},
                            "contentChanges": [{"text": repaired}],
                        })
                        self.assertEqual(receive()["params"], dict(uri=uri, version=-1, diagnostics=[]))
                        send("textDocument/didChange", {
                            "textDocument": {"uri": uri, "version": -2},
                            "contentChanges": [{"text": incomplete}],
                        })
                        send("textDocument/didChange", {
                            "textDocument": {"uri": uri, "version": 2},
                            "contentChanges": [{"text": repaired}],
                        })
                    clean = receive()
                    self.assertEqual(clean["method"], "textDocument/publishDiagnostics")
                    self.assertEqual(clean["params"], dict(uri=uri, version=2, diagnostics=[]))
                    send("textDocument/didChange", {
                        "textDocument": {"uri": uri, "version": 1},
                        "contentChanges": [{"text": incomplete}],
                    })
                    send("textDocument/didChange", {
                        "textDocument": {"uri": uri, "version": 2},
                        "contentChanges": [{"text": incomplete}],
                    }, escape_uri=True)
                    send("textDocument/didClose", {"textDocument": {"uri": uri}}, escape_uri=True)
                    self.assertEqual(receive(escaped_uri=True)["params"], dict(uri=uri, diagnostics=[]))
                    document.update(version=1, text="fn wide(x: u64) -> u64 { missing }")
                    send("textDocument/didOpen", {"textDocument": document})
                    error, = receive()["params"]["diagnostics"]
                    self.assertEqual(error["code"], "name")
                    self.assertEqual(error["data"]["message"], "unknown variable `missing`")
                    self.assertIn("Help:", error["message"])
                    prefix = '"café📦" '
                    send("textDocument/didChange", {
                        "textDocument": {"uri": uri, "version": 2},
                        "contentChanges": [{"text": prefix + "@"}],
                    })
                    error, = receive()["params"]["diagnostics"]
                    self.assertEqual(error["message"], "unexpected character")
                    column = {"utf-16": len(prefix) + 1, "utf-8": len(prefix.encode()),
                              "utf-32": len(prefix)}[encoding or "utf-16"]
                    self.assertEqual(error["range"], {
                        "start": {"line": 0, "character": column},
                        "end": {"line": 0, "character": column + 1},
                    })
                    point = {"line": 0, "character": 0}
                    send("textDocument/didChange", {
                        "textDocument": {"uri": uri, "version": 4},
                        "contentChanges": [{"range": {"start": point, "end": point}, "text": repaired}],
                    })
                    send("textDocument/didChange", {
                        "textDocument": {"uri": uri, "version": 3},
                        "contentChanges": [{"text": "fn answer() -> u8 { true }"}],
                    })
                    params = receive()["params"]
                    self.assertEqual(params["version"], 3)
                    error, = params["diagnostics"]
                    self.assertEqual(error["code"], "type")
                    self.assertEqual(error["message"], "expected `u8`, found `bool`")
                    send("textDocument/didChange", {
                        "textDocument": {"uri": uri, "version": 2147483647},
                        "contentChanges": [{"text": repaired}],
                    }, escape_uri=True)
                    self.assertEqual(receive(escaped_uri=True)["params"],
                                     dict(uri=uri, version=2147483647, diagnostics=[]))
                    send("textDocument/didChange", {
                        "textDocument": {"uri": uri, "version": 2147483646},
                        "contentChanges": [{"text": incomplete}],
                    })
                    if broken:
                        self.check_editor_requests(send, receive, caps, uri, encoding or "utf-16")
                        if encoding in ("utf-16", "utf-32"):
                            self.check_editor_workspace(send, receive, caps, encoding == "utf-16")
                    if encoding is None:
                        source = ROOT / "examples/counter/src/main.gilt"
                        text = source.read_text()
                        bad = text.replace("\n    count\n", "\n    missing\n")
                        document.update(uri=source.as_uri(), version=1, text=bad)
                        send("textDocument/didOpen", {"textDocument": document})
                        error, = receive()["params"]["diagnostics"]
                        self.assertEqual(error["data"]["message"], "unknown variable `missing`")
                        self.assertEqual(error["data"]["start"], bad.index("missing"))
                        send("textDocument/didChange", {
                            "textDocument": {"uri": source.as_uri(), "version": 2},
                            "contentChanges": [{"text": text}],
                        })
                        self.assertEqual(receive()["params"], dict(uri=source.as_uri(), version=2, diagnostics=[]))
                        wrong = text[:text.index("-> u8\n")] + "-> bool { true }\n"
                        send("textDocument/didChange", {
                            "textDocument": {"uri": source.as_uri(), "version": 3},
                            "contentChanges": [{"text": wrong}],
                        })
                        issue, = receive()["params"]["diagnostics"]
                        self.assertIn("expected button_increment(u16) -> u8", issue["message"])
                        self.assertEqual(issue["data"]["start"], wrong.index("true"))
                        self.assertEqual(issue["data"]["end"], wrong.index("true") + 4)
                        send("textDocument/didChange", {
                            "textDocument": {"uri": source.as_uri(), "version": 4},
                            "contentChanges": [{"text": text}],
                        })
                        self.assertEqual(receive()["params"], dict(uri=source.as_uri(), version=4, diagnostics=[]))
                        missing = "// café\n" + text + "\nfn switch_extra(state: u16) -> u8 { 42 }\n"
                        send("textDocument/didChange", {
                            "textDocument": {"uri": source.as_uri(), "version": 5},
                            "contentChanges": [{"text": missing}],
                        })
                        issue, = receive()["params"]["diagnostics"]
                        self.assertIn("missing function checked_extra", issue["message"])
                        start = missing.encode().index(b"42")
                        self.assertEqual((issue["data"]["start"], issue["data"]["end"]), (start, start + 2))
                        send("textDocument/didChange", {
                            "textDocument": {"uri": source.as_uri(), "version": 6},
                            "contentChanges": [{"text": missing + "fn checked_extra(state: u16) -> bool { false }\n"}],
                        })
                        self.assertEqual(receive()["params"], dict(uri=source.as_uri(), version=6, diagnostics=[]))
                    send("shutdown", request=0)
                    self.assertEqual(receive(), {"jsonrpc": "2.0", "id": 0, "result": None})
                    send("textDocument/didClose", {"textDocument": {"uri": uri}})
                    send("initialize", {}, "late")
                    rejected = receive()
                    self.assertEqual(rejected["id"], "late")
                    self.assertEqual(rejected["error"]["code"], -32600)
                    send("exit")
                    self.assertEqual(server.wait(timeout=5), 0)
                    self.assertTrue(select.select([server.stdout], [], [], 2)[0])
                    self.assertEqual(server.stdout.read(1), b"")
                    return clean
                finally:
                    if server.poll() is None:
                        server.kill()

        self.assertEqual(session(True), session(False))
        self.assertEqual(session(True, "utf-8"), session(False, "utf-8"))
        self.assertEqual(session(True, "utf-16"), session(False, "utf-16"))
        self.assertEqual(session(True, "utf-32"), session(False, "utf-32"))

    def check_editor_requests(self, send, receive, caps, uri, encoding):
        def request(method, **params):
            send("textDocument/" + method, dict(textDocument=dict(uri=uri), **params),
                 method, escape_uri=True)
            reply = receive()
            self.assertEqual(reply["id"], method)
            return reply

        def change(version, text):
            send("textDocument/didChange", dict(textDocument=dict(uri=uri, version=version),
                                               contentChanges=[dict(text=text)]))
            params = receive()["params"]
            self.assertEqual((params["uri"], params["version"]), (uri, version))
            return params["diagnostics"]

        def span(line, start, end):
            return dict(start=dict(line=line, character=start), end=dict(line=line, character=end))

        def formatted(text):
            self.source.write_text(text)
            run(self.tool, "fmt", self.source, cwd=self.work, check=True)
            edit, = request("formatting")["result"]
            lines = text.splitlines(keepends=True) + [""]

            def offset(position):
                line, column = position["line"], position["character"]
                self.assertTrue(lines[line].isascii())
                self.assertLessEqual(column, len(lines[line]))
                return len("".join(lines[:line])) + column

            start = offset(edit["range"]["start"])
            end = offset(edit["range"]["end"])
            self.assertEqual((start, end), (0, len(text)))
            applied = text[:start] + edit["newText"] + text[end:]
            self.assertEqual(applied, self.source.read_text())
            return applied

        for provider in ("documentFormatting", "documentSymbol", "hover", "definition", "references"):
            self.assertTrue(caps[provider + "Provider"])
        send("textDocument/didClose", {"textDocument": {"uri": uri}})
        self.assertEqual(receive()["params"], dict(uri=uri, diagnostics=[]))
        self.assertEqual(request("formatting")["error"]["code"], -32602)
        original = "fn answer()->u8{42}"
        send("textDocument/didOpen", {"textDocument": dict(uri=uri, version=1, text=original)})
        self.assertEqual(receive()["params"]["diagnostics"], [])
        self.assertEqual(request("formatting")["result"], [
            dict(range=span(0, 0, 19), newText="fn answer() -> u8\n{\n    42\n}\n")
        ])
        caller = "fn read()->u8{answer()}"
        moved = caller + "\r\n  " + original
        self.assertEqual(change(2, moved), [])
        for old in (uri + ".proof", uri + "%2Eproof", uri + ".pr%6fo%66",
                    uri + "%2e%70%72%6F%6F%66?x=1#here", "file:/bad%2Eproof",
                    "FILE:///bad%2Eproof", "file://localhost/bad%2Eproof",
                    "file://LOCAL%68OST/bad%2Eproof"):
            send("textDocument/didOpen", {"textDocument": dict(uri=old, version=1, text=original)})
            params = receive()["params"]
            self.assertEqual(params["uri"], old)
            error, = params["diagnostics"]
            self.assertIn(old, error["message"])
            self.assertIn("rename", error["message"])
            self.assertIn(".gilt", error["message"])
        for current in (uri + "%2Egilt", uri + "%252Eproof", uri + "%23ok.gilt?x=.proof",
                        "untitled:/bad%2Eproof", "file://remote/bad%2Eproof",
                        "FILE://localhost.example/bad.proof"):
            send("textDocument/didOpen", {"textDocument": dict(uri=current, version=1, text=original)})
            self.assertEqual(receive()["params"], dict(uri=current, version=1, diagnostics=[]))
        send("textDocument/didChange", dict(textDocument=dict(uri=uri, version=1),
                                           contentChanges=[dict(text=original)]))
        self.assertIn("fn answer() -> u8", formatted(moved))
        call = dict(line=0, character=15)
        declaration = dict(uri=uri, range=span(1, 5, 11))
        use = dict(uri=uri, range=span(0, 14, 20))
        self.assertEqual(request("definition", position=call)["result"], declaration)
        self.assertEqual(request("hover", position=call)["result"]["contents"],
                         dict(kind="plaintext", value="fn answer()->u8"))
        self.assertEqual(request("references", position=call)["result"], [use])
        self.assertEqual(request("references", position=call, context=dict(includeDeclaration=True))["result"],
                         [use, declaration])
        symbols = request("documentSymbol")["result"]
        self.assertEqual([s["name"] for s in symbols], ["read", "answer"])
        self.assertEqual(symbols[1], dict(name="answer", kind=12, detail="()->u8",
                                          selectionRange=declaration["range"], range=span(1, 2, 2 + len(original))))

        self.assertTrue(change(3, caller + "\n  fn answer()->u8{"))
        self.assertIsNone(request("definition", position=call)["result"])
        self.assertIsNone(request("hover", position=call)["result"])
        self.assertEqual(request("formatting")["error"]["code"], -32603)
        self.assertEqual([s["name"] for s in request("documentSymbol")["result"]], ["read"])
        self.assertEqual(change(4, original + "\n" + caller), [])
        self.assertEqual(request("definition", position=dict(line=1, character=15))["result"],
                         dict(uri=uri, range=span(0, 3, 9)))
        prefix = "📦 "
        self.assertTrue(change(5, "fn bad()->bool{}\r\n// fn fake()->bool{true}\n" +
                               prefix + "fn f(f:bool)->bool{f} fn g()->bool{f(true)}"))
        start = {"utf-8": 5, "utf-16": 3, "utf-32": 2}[encoding]
        symbols = request("documentSymbol")["result"]
        self.assertEqual([s["name"] for s in symbols], ["f", "g"])
        self.assertEqual(symbols[0]["selectionRange"], span(2, start + 3, start + 4))
        local = dict(line=2, character=start + 19)
        self.assertEqual(request("definition", position=local)["result"],
                         dict(uri=uri, range=span(2, start + 5, start + 6)))
        self.assertEqual(request("hover", position=local)["result"]["contents"]["value"], "f: bool")
        self.assertEqual(request("references", position=local)["result"],
                         [dict(uri=uri, range=span(2, start + 19, start + 20))])
        quoted = 'fn label()->string{"café📦\\n"}'
        change(6, quoted)
        self.source.write_text(quoted)
        self.assertNotEqual(run(self.tool, "fmt", self.source, cwd=self.work).returncode, 0)
        self.assertEqual(request("formatting")["error"]["code"], -32603)
        self.assertEqual(request("documentSymbol")["result"][0]["range"],
                         span(0, 0, len(quoted) + {"utf-8": 4, "utf-16": 1, "utf-32": 0}[encoding]))
        for version, ty in enumerate(("Option<u64>", "Result<bool, u8>"), 7):
            text = f"fn copy(x:{ty},y:u8)->{ty}{{x}}"
            self.assertEqual(change(version, text), [])
            use = dict(line=0, character=text.rindex("x"))
            self.assertEqual(request("hover", position=use)["result"]["contents"]["value"], f"x: {ty}")

        caller = "fn read()->u8{f(1)}"
        call = dict(line=0, character=14)
        valid = caller + "\nfn f(x:u8)->u8{x}"
        self.assertEqual(change(9, valid), [])
        definition = dict(uri=uri, range=span(1, 3, 4))
        self.assertEqual(request("definition", position=call)["result"], definition)
        malformed = ("x:", "x", ":u8", "x:Unknown", "x:@u8", "x:u8 y:u8", "x:u8,,y:u8",
                     "x:Option<>", "x:Option<u64", "x:Option<u8,u8>", "x:Result<u8>",
                     "x:Result<u8,>", "x:Result<u8,unknown>", "x:u8,x:u8")
        for version, params in enumerate(malformed, 10):
            broken = f"fn f({params})->u8{{x}}"
            change(version, caller + "\n" + broken + "\nfn ok()->u8{1}")
            self.assertEqual([s["name"] for s in request("documentSymbol")["result"]], ["read", "ok"], params)
            for position in (call, dict(line=1, character=broken.rindex("x"))):
                for method in ("hover", "definition", "references"):
                    self.assertIsNone(request(method, position=position)["result"], (params, method))
        self.assertEqual(change(10 + len(malformed), valid), [])
        self.assertEqual(request("definition", position=call)["result"], definition)
        local = dict(line=1, character=15)
        self.assertEqual(request("hover", position=local)["result"]["contents"]["value"], "x: u8")
        self.assertEqual(request("references", position=local)["result"], [dict(uri=uri, range=span(1, 15, 16))])
        for version, ty in enumerate(("f32", "float32", "f64", "float64"), 30):
            text = f"fn echo(x:{ty})->{ty}{{x}}"
            self.assertEqual(change(version, text), [], ty)
            use = dict(line=0, character=text.rindex("x"))
            self.assertEqual(request("hover", position=use)["result"]["contents"]["value"], f"x: {ty}")
            self.assertEqual(request("definition", position=use)["result"],
                             dict(uri=uri, range=span(0, 8, 9)))
            short = "f" + ty[-2:]
            output = formatted(text)
            self.assertIn(f"fn echo(x: {short}) -> {short}", output)
            path = self.source.with_suffix(Path(uri).suffix)
            path.write_text(output)
            run(self.tool, "fmt", path, "--check", check=True)

    def check_editor_workspace(self, send, receive, caps, transactional):
        root = self.work / ("modules " + str(transactional))
        root.mkdir()
        provider, caller, unrelated = [root / name for name in ("lib.gilt", "use.gilt", "other.gilt")]
        (root / "modules.json").write_text(json.dumps([
            dict(file=provider.name), dict(file=caller.name, imports=[0]), dict(file=unrelated.name)
        ]))
        saved = "fn size()->u8{1}"
        provider.write_text(saved)
        unrelated.write_text(saved)
        source = "fn read(size:u8)->u8{size()+size}"
        caller.write_text("fn old()->u8{0}")

        def update(path, text, version=1):
            doc = dict(uri=path.as_uri(), version=version)
            if version == 1:
                send("textDocument/didOpen", dict(textDocument=dict(doc, text=text)))
            else:
                send("textDocument/didChange", dict(textDocument=doc, contentChanges=[dict(text=text)]))
            self.assertEqual(receive()["params"]["uri"], doc["uri"])

        def request(method, path=caller, line=0, column=21, **params):
            send("textDocument/" + method, dict(textDocument=dict(uri=path.as_uri()),
                 position=dict(line=line, character=column), **params), method)
            reply = receive()
            if reply.get("method") == "window/showMessage":
                self.assertEqual(method, "rename")
                self.assertIn("contract", reply["params"]["message"])
                reply = receive()
            elif method == "rename" and path in (caller, provider) and column != 29:
                self.assertIsNone(reply["result"])
            self.assertEqual(reply["id"], method)
            return reply["result"]

        def span(line, start, end):
            return dict(start=dict(line=line, character=start), end=dict(line=line, character=end))

        update(caller, source)
        definition = dict(uri=provider.as_uri(), range=span(0, 3, 7))
        self.assertEqual(request("definition"), definition)
        self.assertEqual(caps["renameProvider"], dict(prepareProvider=True))
        self.assertIsNone(request("prepareRename"))
        self.assertIsNone(request("rename", newName="width"))
        update(provider, saved)
        update(provider, "// 📦\r\n" + saved, 2)
        definition["range"] = span(1, 3, 7)
        self.assertEqual(request("definition"), definition)
        call = dict(uri=caller.as_uri(), range=span(0, 21, 25))
        self.assertEqual(request("references", context=dict(includeDeclaration=True)), [definition, call])
        self.assertEqual(request("references", provider, 1, 4), [call])
        self.assertEqual(request("definition", column=29), dict(uri=caller.as_uri(), range=span(0, 8, 12)))
        self.assertEqual(request("prepareRename"), call["range"] if transactional else None)
        edits = [dict(textDocument=dict(uri=loc["uri"], version=version),
                      edits=[dict(range=loc["range"], newText="width")])
                 for loc, version in ((definition, 2), (call, 1))]
        self.assertEqual(request("rename", newName="width"),
                         dict(documentChanges=edits) if transactional else None)
        for name in ("", "2x", "bad-name", "fn", "Some", "read"):
            self.assertIsNone(request("rename", newName=name), name)
        self.assertEqual(request("rename", column=29, newName="count"), dict(documentChanges=[
            dict(textDocument=dict(uri=caller.as_uri(), version=1),
                 edits=[dict(range=span(0, i, i+4), newText="count") for i in (8, 28)])
        ]))
        update(caller, source + "\nfn unfinished(", 2)
        self.assertEqual(request("definition"), definition)
        self.assertIsNone(request("prepareRename"))
        self.assertIsNone(request("rename", provider, 1, 4, newName="width"))
        update(caller, source.replace("u8{", "bool{"), 3)
        self.assertIsNone(request("rename", newName="width"))
        update(caller, source, 4)
        self.assertEqual(request("definition"), definition)
        if transactional:
            edits[1]["textDocument"]["version"] = 4
            unrelated.unlink()
            self.assertEqual(request("rename", newName="width"), dict(documentChanges=edits))
            unrelated.write_text(saved)
            caller.chmod(0o400)
            self.assertIsNone(request("rename", newName="width"))
            caller.chmod(0o600)
        manifest = root / "modules.json"
        ambiguous = [dict(file=provider.name), dict(file=unrelated.name),
                     dict(file=caller.name, imports=[0, 1])]
        update(manifest, json.dumps(ambiguous))
        self.assertIsNone(request("definition"))
        self.assertEqual(request("references", provider, 1, 4), [])
        self.assertIsNone(request("rename", provider, 1, 4, newName="width"))
        duplicate = [dict(file=provider.name), dict(file=caller.name, imports=[0])]
        update(manifest, json.dumps(duplicate + [duplicate[1]]), 2)
        self.assertIsNone(request("rename", provider, 1, 4, newName="width"))
        update(manifest, manifest.read_text(), 3)
        self.assertEqual(request("definition"), definition)
        send("textDocument/didClose", dict(textDocument=dict(uri=provider.as_uri())))
        self.assertEqual(receive()["params"], dict(uri=provider.as_uri(), diagnostics=[]))
        self.assertEqual(request("definition"), dict(uri=provider.as_uri(), range=span(0, 3, 7)))
        self.assertEqual(provider.read_text(), saved)
        self.assertEqual(caller.read_text(), "fn old()->u8{0}")
        independent = self.work / ("project " + str(transactional))
        independent.mkdir()
        local = independent / "local.gilt"
        update(local, "fn pick(r:Result<u8,u8>)->u8{match r {\nOk(n) => n,\nErr(n) => n }}")
        self.assertEqual(request("definition", local, 2, 10),
                         dict(uri=local.as_uri(), range=span(2, 4, 5)))
        self.assertEqual(request("rename", local, 1, 3, newName="value"), dict(documentChanges=[
            dict(textDocument=dict(uri=local.as_uri(), version=1),
                 edits=[dict(range=span(1, i, i+1), newText="value") for i in (3, 9)])
        ]))
        for name in ("_", "r", "result", "decreases"):
            self.assertIsNone(request("rename", local, 1, 3, newName=name))
        self.assertEqual(request("rename", local, 0, 4, newName="choose"),
                         dict(changes={local.as_uri(): [dict(range=span(0, 3, 7), newText="choose")]}))
        project = independent / "gilt.json"
        src = independent / "src"
        src.mkdir()
        ordinary = src / "f.gilt"
        ordinary.write_text(saved)
        text = "fn f(x:bool)->bool requires x; ensures result == x; { ((x)) }\r\n// x\r\nfn g(x:u8)->u8{x}"
        trusted = independent / "review cases.gilt"
        trusted.write_text(text)
        policy = dict(contracts=local.name, proof="required",
                      examples={"src/f.gilt": trusted.name})
        project.write_text(json.dumps(dict(edition=1, sources=["src"], verify=policy)))
        update(ordinary, saved)
        self.assertEqual(request("prepareRename", ordinary, 0, 4), span(0, 3, 7))
        pending = independent / "pending.gilt"
        policy["examples"]["src/f.gilt"] = pending.name
        update(project, json.dumps(dict(edition=1, sources=["src"], verify=policy)))
        update(ordinary, text, 7)
        self.assertEqual(request("prepareRename", ordinary, 0, 28), span(0, 28, 29))
        self.assertEqual(request("rename", ordinary, 0, 28, newName="flag"), dict(documentChanges=[
            dict(textDocument=dict(uri=ordinary.as_uri(), version=7),
                 edits=[dict(range=span(0, i, i+1), newText="flag") for i in (5, 28, 49, 56)])
        ]))
        for path in (trusted, pending):
            update(path, text)
            self.assertIsNone(request("prepareRename", path, 0, 28))
            self.assertIsNone(request("rename", path, 0, 28, newName="flag"))
        self.assertIsNone(request("rename", local, 0, 4, newName="choose"))
        self.assertEqual(ordinary.read_text(), saved)
        self.assertEqual(trusted.read_bytes(), text.encode())
        runtime = src / "loop.gilt"
        program = """program {
  let total = 0;
  if 1 { let n = 1; total = total + n; }
  if 1 { let n = 2; print(n); }
  print(total);
}"""
        update(runtime, program)
        self.assertEqual(request("definition", runtime, 2, 36),
                         dict(uri=runtime.as_uri(), range=span(2, 13, 14)))
        self.assertEqual(request("references", runtime, 2, 13),
                         [dict(uri=runtime.as_uri(), range=span(2, 36, 37))])
        self.assertEqual(request("rename", runtime, 2, 36, newName="step"), dict(documentChanges=[
            dict(textDocument=dict(uri=runtime.as_uri(), version=1),
                 edits=[dict(range=span(2, i, i+1), newText="step") for i in (13, 36)])
        ]))
        for name in ("total", "print", "_", "invariant", "1bad", "json_kind", "files"):
            self.assertIsNone(request("rename", runtime, 2, 13, newName=name))
        update(runtime, program[:-1], 2)
        self.assertIsNone(request("prepareRename", runtime, 2, 13))
        self.assertIsNone(request("rename", runtime, 2, 13, newName="step"))
        buffers = """program {
  bytes data[8];
  slice shared s = data[0,2] {
    if 1 { print(s[0]); write("s"); } // s
  }
  slice s = data[2,2] { s[1] = 0; }
}"""
        update(runtime, buffers, 3)
        self.assertEqual(request("prepareRename", runtime, 3, 17), span(3, 17, 18))
        self.assertEqual(request("rename", runtime, 3, 17, newName="part"), dict(documentChanges=[
            dict(textDocument=dict(uri=runtime.as_uri(), version=3),
                 edits=[dict(range=span(line, i, i+1), newText="part") for line, i in ((2, 15), (3, 17))])
        ]))
        self.assertEqual(request("references", runtime, 1, 8), [
            dict(uri=runtime.as_uri(), range=span(2, 19, 23)),
            dict(uri=runtime.as_uri(), range=span(5, 12, 16))])
        self.assertEqual(request("rename", runtime, 1, 8, newName="payload"), dict(documentChanges=[
            dict(textDocument=dict(uri=runtime.as_uri(), version=3),
                 edits=[dict(range=span(line, i, i+4), newText="payload")
                        for line, i in ((1, 8), (2, 19), (5, 12))])
        ]))
        self.assertIsNone(request("rename", runtime, 1, 8, newName="s"))
        self.assertIsNone(request("rename", runtime, 3, 17, newName="data"))
        update(pending, buffers, 2)
        self.assertIsNone(request("prepareRename", pending, 1, 8))
        self.assertIsNone(request("rename", pending, 1, 8, newName="payload"))
        alias = src / "alias.gilt"
        alias.hardlink_to(trusted)
        update(alias, text)
        self.assertIsNone(request("rename", alias, 0, 28, newName="flag"))
        update(project, "{", 2)
        self.assertIsNone(request("rename", ordinary, 0, 28, newName="flag"))
        project.unlink()
        update(project, json.dumps(dict(edition=1, sources=["src"], verify=policy)), 3)
        self.assertEqual(request("prepareRename", ordinary, 0, 28), span(0, 28, 29))
        self.assertIsNone(request("prepareRename", pending, 1, 8))

    def build(self, targets=NATIVE_WEB, **kwargs):
        result = run(self.tool, "build", self.source, "--baseline", self.trusted,
                     *targets, "--out", self.out, cwd=self.work, **kwargs)
        if "all" in targets and "exe" not in targets and result.returncode == 0:
            self.assertTrue((self.out / "program.wasm").is_file())
        return result

    def run_label_caller(self, reviewed, code):
        self.trusted.write_text(reviewed)
        self.source.write_text(reviewed)
        built = self.build(("--target", "native", "--json"), check=True)
        self.assertEqual(json.loads(built.stdout)["source_proof"]["status"], "passed")
        caller = self.work / "caller.c"
        caller.write_text(r'''
            #include <assert.h>
            #include <stdint.h>
            #include <stdlib.h>
            #include <string.h>
            typedef struct { const uint8_t *data; uint64_t len; } gilt_utf8;
            extern void gilt_utf8_release(gilt_utf8 *);

            static size_t live, budget = SIZE_MAX, allocations = SIZE_MAX;
            void *tracked_malloc(size_t size) {
                if (!allocations || size > budget) return NULL;
                void *p = malloc(size);
                if (p) { live++; budget -= size; allocations--; }
                return p;
            }
            void tracked_free(void *p) {
                if (p) { assert(live); live--; }
                free(p);
            }
        ''' + code)
        cc = os.environ.get("CC", "gcc")
        run(cc, "-std=c11", "-DGILT_LIBRARY", "-Dmalloc=tracked_malloc",
            "-Dfree=tracked_free", "-c", self.out / "program.c", "-o", "policy.o",
            cwd=self.work, check=True)
        run(cc, "-std=c11", caller, "policy.o", "-o", "caller", cwd=self.work, check=True)
        run(self.work / "caller", check=True)

    def test_installed_native_label(self):
        reviewed = (ROOT / "tests/fixtures/label-slice.gilt").read_text()
        self.run_label_caller(reviewed, r'''
            extern int32_t gilt_c_v1_label(gilt_utf8, uint64_t, uint64_t, gilt_utf8 *);
            int main(void) {
                const uint8_t bytes[] = "a😀é\0z";
                gilt_utf8 out = {0};
                for (int i = 0; i < 1000; i++) {
                    uint8_t *input = malloc(sizeof bytes - 1);
                    memcpy(input, bytes, sizeof bytes - 1);
                    gilt_utf8 s = {input, sizeof bytes - 1};
                    budget = 5;
                    assert(gilt_c_v1_label(s, 1, 2, &out) == 2);
                    assert(!out.data && !out.len && !live);
                    budget = 6;
                    assert(!gilt_c_v1_label(s, 1, 2, &out));
                    free(input);
                    assert(live == 1 && out.len == 6 && !memcmp(out.data, "😀é", 6));
                    gilt_utf8_release(&out);
                    assert(!out.data && !out.len && !live);
                }
                budget = SIZE_MAX;
                gilt_utf8 bad = {(const uint8_t *)"x\xed\xa0\x80", 4};
                assert(gilt_c_v1_label(bad, 0, 1, &out) == 1);
                assert(!out.data && !out.len && !live);
                gilt_utf8 s = {bytes, sizeof bytes - 1};
                assert(!gilt_c_v1_label(s, 2, 3, &out));
                assert(out.len == 4 && !memcmp(out.data, "é\0z", 4));
                gilt_utf8_release(&out);
                uint8_t long_label[33] = {0};
                assert(gilt_c_v1_label((gilt_utf8){long_label, 33}, 0, 1, &out) == 3);
                assert(gilt_c_v1_label(s, 5, 1, &out) == 3);
                assert(!out.data && !out.len && !live);
                assert(!gilt_c_v1_label(s, 5, 0, &out));
                assert(!out.data && !out.len && !live);
            }
        ''')

    def test_installed_label_cleans_up_temporary_text(self):
        reviewed = 'fn prefix() -> string ensures result.utf8_bytes == 3; { "x" + "é" }'
        self.run_label_caller(reviewed, r'''
            extern int32_t gilt_c_v1_prefix(gilt_utf8 *);
            int main(void) {
                gilt_utf8 out = {0};
                allocations = 1;
                assert(gilt_c_v1_prefix(&out) == 2);
                assert(!allocations && !live && !out.data && !out.len);
                allocations = 2;
                assert(!gilt_c_v1_prefix(&out));
                assert(out.len == 3 && !memcmp(out.data, "xé", 3));
                gilt_utf8_release(&out);
                assert(!live);
            }
        ''')

    def test_installed_label_slice(self):
        reviewed = (ROOT / "tests/fixtures/label-slice.gilt").read_text()
        self.trusted.write_text(reviewed)
        self.source.write_text(reviewed)
        prove = (self.tool, "prove", self.source, "--baseline", self.trusted, "--json")
        report = json.loads(run(*prove, check=True).stdout)
        self.assertEqual(report["status"], "passed")
        self.assertIn("examples passed: 4", run(self.tool, "samples", self.source, check=True).stdout)
        self.source.write_text(reviewed.replace('== "😀é"', '== "é😀"'))
        self.assertIn("test middle failed", run(self.tool, "samples", self.source).stderr)
        self.assertEqual(run(self.tool, "prove", self.source).returncode, 1)
        broken = reviewed.replace(" && start + n <= s.scalar_count", "")
        self.source.write_text(broken)
        changed = run(*prove)
        self.assertNotEqual(changed.returncode, 0)
        self.assertIn("contract or test changed", changed.stdout)
        result = run(self.tool, "prove", self.source, "--json")
        self.assertEqual(result.returncode, 1, result)
        report = json.loads(result.stdout)
        self.assertTrue(report["functions"][0]["counterexample_replayed"], report)
        error = report["diagnostics"][0]
        self.assertEqual(error["expression"], "s.slice(start, n)")
        inputs = error["counterexample"]
        self.assertLessEqual(len(inputs["s"].encode()), 32)
        self.assertGreater(int(inputs["start"]) + int(inputs["n"]), len(inputs["s"]))

    def test_installed_unsupported_scalar_ranges(self):
        for name in ("b", "longer"):
            for ty, flags in (("int16", ("--backend", "direct")),
                              ("string", ("--target", "web")),
                              ("f32", ("--target", "wasm")),
                              ("string", ("--target", "wasm")),
                              ("uint32", ("--emit", "object")),
                              ("string", ("--emit", "object"))):
                with self.subTest(name=name, ty=ty, flags=flags):
                    prefix = f"// café 📦\nfn {name}()->u8 {{ 0 }}\n"
                    source = prefix + f"fn adjust(x: {ty}) -> {ty} {{ x }}"
                    self.source.write_text(source)
                    self.trusted.write_text(f"fn {name}()->u8 {{ 1 }}\nfn adjust(x:{ty})->{ty} {{ x }}")
                    start = source.encode().index(ty.encode())
                    human = self.build(flags)
                    self.assertEqual(human.returncode, 2, human)
                    self.assertIn(f"{self.source}: ", human.stderr)
                    self.assertIn(f"at bytes {start}..{start + len(ty)}: {ty}", human.stderr)
                    self.assertFalse(self.out.exists())
                    result = self.build((*flags, "--json"))
                    self.assertEqual(result.returncode, 2, result)
                    report = json.loads(result.stdout)
                    self.assertIn("diagnostics", report, result)
                    error, = report["diagnostics"]
                    self.assertEqual(error["source"], str(self.source))
                    self.assertEqual((error["start"], error["end"], error["expression"]),
                                     (start, start + len(ty), ty))
                    self.assertFalse(self.out.exists())

    def test_installed_slice_signs(self):
        for bounds in ("1, 1", "0 - 1, 1", "1, 0 - 1"):
            with self.subTest(bounds=bounds):
                expr = f"result.slice({bounds})"
                source = f'fn label() -> string ensures {expr}.scalar_count == 1; {{ "ab" }}'
                self.source.write_text(source + '\ntest example { label() == "ab" }')
                samples = run(self.tool, "samples", self.source)
                self.source.write_text(source)
                proof = run(self.tool, "prove", self.source, "--json")
                if bounds == "1, 1":
                    self.assertEqual(samples.returncode, 0, samples)
                    self.assertEqual(proof.returncode, 0, proof)
                else:
                    self.assertEqual(samples.returncode, 1, samples)
                    self.assertEqual(proof.returncode, 1, proof)
                    report = json.loads(proof.stdout)
                    self.assertTrue(report["functions"][0]["counterexample_replayed"], report)
                    self.assertEqual(report["diagnostics"][0]["expression"], expr)

    def test_installed_rounded_threshold(self):
        reviewed = (ROOT / "tests/fixtures/threshold.gilt").read_text()
        self.trusted.write_text(reviewed)
        self.source.write_text(reviewed)
        prove = (self.tool, "prove", self.source, "--baseline", self.trusted, "--json")
        report = json.loads(run(*prove, check=True).stdout)
        function, = report["functions"]
        self.assertEqual((function["non_vacuity"], function["counterexample_query"]), ("sat", "unsat"))
        run(*prove, "--modular", check=True)
        self.build(("--target", "native"), check=True)
        vectors = [
            (0x4B7FFFFF, 0), (0x4B800000, 0), (0x4B800001, 1),
            (0x7F7FFFFF, 1), (0x7F800000, 0), (0xFF800000, 0),
            (0x7FC00001, 0), (0xFFC00001, 0), (0x80000000, 0), (1, 0),
        ]
        records = "".join(f"0 {bits}\n" for bits, _ in vectors)
        result = run(self.out / "program", input=records, check=True)
        self.assertEqual(result.stdout, "".join(f"{expected}\n" for _, expected in vectors))
        broken = reviewed.replace("x.is_finite && x +", "x +")
        self.source.write_text(broken)
        failed = run(*prove)
        self.assertEqual(failed.returncode, 1, failed)
        report = json.loads(failed.stdout)
        self.assertTrue(report["functions"][0]["counterexample_replayed"], report)
        error, = report["diagnostics"]
        self.assertEqual(error["counterexample"], {"x": {"type": "f32", "bits": "0x7f800000"}})
        clause = "result == (x.is_finite && x > 16777216.0)"
        self.assertEqual(broken[error["start"]:error["end"]], clause)
        human = run(*prove[:-1])
        self.assertIn("x=f32:0x7f800000", human.stderr)
        self.source.write_text(reviewed.replace("x + 1.0", "x + 2.0"))
        failed = run(*prove)
        self.assertEqual(failed.returncode, 1, failed)
        error, = json.loads(failed.stdout)["diagnostics"]
        self.assertEqual(error["counterexample"], {"x": {"type": "f32", "bits": "0x4b800000"}})
        self.assertEqual(self.trusted.read_text(), reviewed)

    def test_installed_nested_reading_addition(self):
        for width, other in (("f32", "f64"), ("f64", "f32")):
            with self.subTest(width=width):
                reviewed = (f"fn above(x:{width})->bool ensures result == (x > 2.0); "
                            "{x > (1.0 + 1.0)}")
                self.trusted.write_text(reviewed)
                self.source.write_text(reviewed)
                prove = (self.tool, "prove", self.source, "--baseline", self.trusted, "--json")
                run(*prove, check=True)
                self.source.write_text(reviewed.replace("1.0 + 1.0", f"convert<{other}>(x) + 1.0"))
                failed = run(*prove)
                self.assertEqual(failed.returncode, 2, failed)
                error, = json.loads(failed.stdout)["diagnostics"]
                self.assertEqual(error["message"], f"expected `{width}`, found `{other}`")
                self.assertIn(f"convert<{other}>(x)", error["expression"])

    def test_installed_rounded_threshold64(self):
        reviewed = (ROOT / "tests/fixtures/threshold64.gilt").read_text()
        self.trusted.write_text(reviewed)
        self.source.write_text(reviewed)
        prove = (self.tool, "prove", self.source, "--baseline", self.trusted, "--json")
        function, = json.loads(run(*prove, check=True).stdout)["functions"]
        self.assertEqual((function["non_vacuity"], function["counterexample_query"]), ("sat", "unsat"))
        run(*prove, "--modular", check=True)
        self.build(("--target", "native"), check=True)
        vectors = [(0x433FFFFFFFFFFFFF, 0), (0x4340000000000000, 0),
                   (0x4340000000000001, 1), (0x7FEFFFFFFFFFFFFF, 1),
                   (0x7FF0000000000000, 0), (0xFFF8000000000001, 0)]
        records = "".join(f"0 {bits}\n" for bits, _ in vectors)
        result = run(self.out / "program", input=records, check=True)
        self.assertEqual(result.stdout, "".join(f"{expected}\n" for _, expected in vectors))
        self.source.write_text(reviewed.replace("x + 1.0", "x + 2.0"))
        failed = run(*prove)
        self.assertEqual(failed.returncode, 1, failed)
        report = json.loads(failed.stdout)
        self.assertTrue(report["functions"][0]["counterexample_replayed"], report)
        error, = report["diagnostics"]
        self.assertEqual(error["counterexample"], {"x": {"type": "f64", "bits": "0x4340000000000000"}})
        self.assertIn("x=f64:0x4340000000000000", run(*prove[:-1]).stderr)

    def test_installed_float_conversion_aliases(self):
        self.trusted.write_text("fn widen(x:f32)->f64 {convert<f64>(x)}")
        source = self.source
        source.write_text("fn widen(x:float32)->float64 {convert<float64>(x)}")
        run(self.tool, "prove", source, "--baseline", self.trusted, check=True)
        run(self.tool, "fmt", source, check=True)
        text = source.read_text()
        self.assertIn("fn widen(x: f32) -> f64", text)
        self.assertIn("convert<f64>(x)", text)
        run(self.tool, "fmt", source, check=True)
        self.assertEqual(source.read_text(), text)

    def test_installed_reading_conversions(self):
        reviewed = """
            fn widen(x:f32)->f64 {convert<f64>(x)}
            fn narrow(x:f64)->f32 requires !(x>16777216.0 || 0.0>x); {convert<f32>(x)}
            fn rounded(x:u64)->f64 {convert<f64>(x)}
            fn signed(x:i32)->f32 {convert<f32>(x)}
            fn increment(x:f64)->f64 {x + 1.0}
        """
        self.trusted.write_text(reviewed)
        self.source.write_text(reviewed)
        self.build(("--target", "native"), check=True)
        vectors = [(0, 0x80000000, 0x8000000000000000), (0, 1, 0x36A0000000000000),
                   (0, 0xFF800000, 0xFFF0000000000000), (1, 0x8000000000000000, 0x80000000),
                   (1, 0x3FF0000010000000, 0x3F800000), (1, 0x3FF0000010000001, 0x3F800001),
                   (2, 9007199254740993, 0x4340000000000000), (3, -16777219, 0xCB800002),
                   (4, 0x433FFFFFFFFFFFFF, 0x4340000000000000),
                   (4, 0x4340000000000000, 0x4340000000000000),
                   (4, 0x4340000000000001, 0x4340000000000002)]
        records = "".join(f"{fn} {bits}\n" for fn, bits, _ in vectors)
        result = run(self.out / "program", input=records, check=True)
        self.assertEqual(result.stdout, "".join(f"{expected}\n" for _, _, expected in vectors))
        invalid = run(self.out / "program", input=f"1 {0x47EFFFFFF0000000}\n", cwd=self.work)
        self.assertNotEqual(invalid.returncode, 0)
        self.source.write_text("fn narrow(x:f64)->f32 {convert<f32>(x)}")
        failed = run(self.tool, "prove", self.source, "--json")
        self.assertEqual(failed.returncode, 1, failed)
        report = json.loads(failed.stdout)
        self.assertTrue(report["functions"][0]["counterexample_replayed"], report)
        error, = report["diagnostics"]
        self.assertEqual(error["code"], "conversion-range")
        magnitude = int(error["counterexample"]["x"]["bits"], 16) & 0x7FFFFFFFFFFFFFFF
        self.assertTrue(0x47EFFFFFF0000000 <= magnitude < 0x7FF0000000000000)

    def test_installed_reading_integer_guard(self):
        reviewed = """fn sample(x:f64)->u8 {
            if x.is_finite && x > -1.0 && 256.0 > x {convert<u8>(x)} else {0}
        }"""
        self.trusted.write_text(reviewed)
        self.source.write_text(reviewed)
        self.build(("--target", "native"), check=True)
        vectors = [(0xBFEFFFFFFFFFFFFF, 0), (0x406FFFFFFFFFFFFF, 255),
                   (0x4070000000000000, 0), (0x7FF8000000000001, 0)]
        records = "".join(f"0 {bits}\n" for bits, _ in vectors)
        result = run(self.out / "program", input=records, check=True)
        self.assertEqual(result.stdout, "".join(f"{expected}\n" for _, expected in vectors))
        for guard in ("x.is_finite && x > -1.0 && 257.0 > x", "!x.is_finite"):
            broken = reviewed.replace("x.is_finite && x > -1.0 && 256.0 > x", guard)
            self.source.write_text(broken)
            failed = run(self.tool, "prove", self.source, "--baseline", self.trusted, "--json")
            self.assertEqual(failed.returncode, 1, failed)
            report = json.loads(failed.stdout)
            self.assertTrue(report["functions"][0]["counterexample_replayed"], report)
            error, = report["diagnostics"]
            self.assertEqual(error["code"], "conversion-range")
            self.assertEqual(broken[error["start"]:error["end"]], "convert<u8>(x)")
            reading = error["counterexample"]["x"]
            self.assertEqual(reading["type"], "f64")
            bits = int(reading["bits"], 16)
            if guard.startswith("!"):
                self.assertEqual(bits & 0x7FF0000000000000, 0x7FF0000000000000)
            else:
                self.assertTrue(0x4070000000000000 <= bits < 0x4070100000000000)
        self.assertEqual(self.trusted.read_text(), reviewed)

    def test_installed_reading_signed_bounds(self):
        reviewed = "fn sample(x:f32)->i8 requires x > -129.0 && 128.0 > x; {convert<i8>(x)}"
        self.trusted.write_text(reviewed)
        self.source.write_text(reviewed)
        self.build(("--target", "native"), check=True)
        records = f"0 {0xC300FFFF}\n0 {0x42FFFFFF}\n"
        self.assertEqual(run(self.out / "program", input=records, check=True).stdout, "-128\n127\n")
        for bits in (0xC3010000, 0x43000000, 0x7F800000, 0xFF800000, 0x7FC00001):
            bad = run(self.out / "program", input=f"0 {bits}\n", cwd=self.work)
            self.assertNotEqual(bad.returncode, 0, hex(bits))

    def test_installed_reading_rejects_float_measure(self):
        self.source.write_text("fn down(x:f64)->u8 decreases x; {if x>1.0 {down(1.0)} else {0}}")
        result = run(self.tool, "prove", self.source, "--json")
        self.assertEqual(result.returncode, 2, result)
        error, = json.loads(result.stdout)["diagnostics"]
        self.assertIn("decreases needs an unsigned integer parameter", error["message"])

    def test_installed_decreases_requires_unsigned_integer(self):
        source = ("fn down(n:u8,x:f32)->u8 ensures result==0; decreases x; "
                  "{if n>0 && x>1.0 {down(n-1,1.0)} else {0}}")
        self.source.write_text(source)
        self.trusted.write_text(source)
        result = run(self.tool, "prove", self.source, "--json")
        self.assertEqual(result.returncode, 2, result)
        error, = json.loads(result.stdout)["diagnostics"]
        start = source.index("x;")
        self.assertEqual((error["start"], error["end"], error["expression"]),
                         (start, start+1, "x"))
        self.assertIn("decreases needs an unsigned integer parameter", error["message"])
        native = ("--target", "native")
        failed = self.build(native)
        self.assertEqual(failed.returncode, 2, failed)
        self.assertIn("decreases needs an unsigned integer parameter", failed.stderr)
        self.assertFalse(self.out.exists())

    def test_installed_unsigned_measure_with_f32_argument(self):
        source = ("fn down(n:u8,x:f32)->u8 ensures result==0; decreases n; "
                  "{if n>0 {down(n-1,x+1.0)} else {0}}")
        self.source.write_text(source)
        self.trusted.write_text(source)
        self.build(("--target", "native"), check=True)
        result = run(self.out / "program", input="0 3 0\n", check=True)
        self.assertEqual(result.stdout, "0\n")

    def test_installed_rounded_threshold_unsupported(self):
        reviewed = (ROOT / "tests/fixtures/threshold.gilt").read_text()
        self.trusted.write_text(reviewed)
        candidate = "// °C\n" + reviewed.replace("x + 1.0", "x % 1.0")
        self.source.write_text(candidate)
        result = run(self.tool, "prove", self.source, "--baseline", self.trusted, "--json")
        self.assertEqual(result.returncode, 2, result)
        error, = json.loads(result.stdout)["diagnostics"]
        start = candidate.encode().index(b"x % 1.0")
        self.assertEqual((error["start"], error["end"], error["expression"]),
                         (start, start+7, "x % 1.0"))
        self.assertIn("unsupported f32", error["message"])
        self.assertNotEqual(self.build(("--target", "native")).returncode, 0)
        self.assertFalse(self.out.exists())
        self.source.write_text(reviewed)
        targets = [("--target", "web"), ("--backend", "direct")]
        if not MISSING:
            targets.append(("--target", "wasm"))
        for flags in targets:
            result = self.build(flags)
            self.assertNotEqual(result.returncode, 0)
            self.assertIn("f32", result.stderr)
            self.assertFalse(self.out.exists())

    def test_installed_label_guard_replay(self):
        reviewed = (ROOT / "tests/fixtures/label-guard.gilt").read_text()
        self.trusted.write_text(reviewed)
        self.source.write_text(reviewed)
        prove = (self.tool, "prove", self.source, "--baseline", self.trusted, "--json")
        run(*prove, check=True)
        broken = reviewed.replace('if s.scalar_count >= 3 { s.slice(1, 2) } else { "" }',
                                  's.slice(1, 2)')
        self.source.write_text(broken)
        result = run(*prove)
        self.assertEqual(result.returncode, 1, result)
        report = json.loads(result.stdout)
        self.assertTrue(report["functions"][0]["counterexample_replayed"], report)
        error = report["diagnostics"][0]
        self.assertEqual(error["code"], "slice-bounds")
        self.assertEqual(broken[error["start"]:error["end"]], "s.slice(1, 2)")
        label = error["counterexample"]["s"]
        self.assertEqual((len(label), len(label.encode()), len(label[0].encode())), (2, 5, 4))
        self.source.write_text(broken + f'\ntest replay {{ label("{label}") == "" }}')
        self.assertIn("test replay failed", run(self.tool, "samples", self.source).stderr)

    def test_installed_label_escape(self):
        for escape in (r"\q", r"\λ", r"\u{}", r"\u{d800}", r"\u{110000}"):
            source = f'fn label() -> string {{ "😀{escape}" }}'
            self.source.write_text(source)
            result = run(self.tool, "prove", self.source, "--json")
            self.assertNotEqual(result.returncode, 0)
            error = json.loads(result.stdout)["diagnostics"][0]
            self.assertEqual(source.encode()[error["start"]:error["end"]], escape.encode())
            self.assertIn("escape", error["message"])

    def test_local_imports_are_rejected_before_publication(self):
        self.source.write_text("program { import colors.math.inc; print(inc(41)); }")
        result = run(self.tool, "runtime", self.source, "--out", self.out)
        self.assertEqual(result.returncode, 2, result)
        self.assertIn("unsupported token at bytes 10..16: import", result.stderr)
        self.assertIn("local packages require the Cargo compiler", result.stderr)
        self.assertFalse(self.out.exists())

    def test_task_scopes_are_rejected_before_publication(self):
        self.source.write_text("program { scope { spawn h(x = 1) { return x; } } }")
        backends = ["c"]
        if platform.system() == "Linux" and platform.machine() == "x86_64":
            backends.append("direct")
        for backend in backends:
            for source in (self.source, ROOT / "examples/browser-search/native.gilt"):
                with self.subTest(backend=backend, source=source):
                    result = run(self.tool, "runtime", source, "--backend", backend,
                                 "--out", self.out)
                    self.assertEqual(result.returncode, 2, result)
                    self.assertFalse(self.out.exists())
                    token = "scope" if source == self.source else "import"
                    start = source.read_bytes().index(token.encode())
                    self.assertEqual(
                        result.stderr,
                        f"gilt: {source}: unsupported token at bytes {start}..{start+len(token)}: {token}\n",
                    )

    def test_installed_collection_examples_are_rejected_before_publication(self):
        backends = ["c"]
        if platform.system() == "Linux" and platform.machine() == "x86_64":
            backends.append("direct")
        for backend in backends:
            for name in ("inventory-list", "inventory-lists", "inventory-map", "inventory"):
                with self.subTest(backend=backend, name=name):
                    source = ROOT / "examples" / f"{name}.gilt"
                    result = run(self.tool, "runtime", source, "--backend", backend,
                                 "--out", self.out)
                    self.assertEqual(result.returncode, 2, result)
                    if backend == "direct":
                        self.assertRegex(result.stderr, "unsupported token|invalid or unsupported runtime program")
                    self.assertFalse(self.out.exists())

    @unittest.skipUnless(platform.system() == "Linux" and platform.machine() == "x86_64",
                         "requires Linux x86-64")
    def test_imperative_driver(self):
        stage = shutil.copytree(self.tool.parent, self.work / "moved stage")
        self.check_imperative_driver(stage / "gilt-driver")

    def check_imperative_driver(self, driver):
        source = self.work / "lookup table.gilt"
        source.write_text("""program {
            let a[3];
            let i = 0;
            while i < 3 { a[i] = 7 + i*4; i = i+1; }
            let index = arg(1);
            print(a[index]);
        }""")
        for backend in ("c", "direct"):
            out = self.work / f"lookup {backend}"
            env = dict(os.environ) if backend == "c" else {"PATH": ""}
            run(driver, "runtime", source, "--backend", backend, "--out", out,
                env=env, check=True)
            program = out / "program"
            for index, expected in [("0", "7\n"), ("1", "11\n"), ("2", "15\n")]:
                self.assertEqual(run(program, index, check=True).stdout, expected)
            for args in [(), ("3",), (str(MAX),)]:
                failed = run(program, *args)
                self.assertEqual((failed.returncode, failed.stdout), (2, ""), failed)
            report = json.loads((out / "build.json").read_bytes())
            self.assertEqual(report["source_sha256"], hashlib.sha256(source.read_bytes()).hexdigest())
            self.assertEqual(report["source_proof"]["status"], "not-run")
            self.assertIsNone(report["baseline_sha256"])
            artifact, = report["artifacts"]
            self.assertEqual(artifact["backend"], backend)
            self.assertEqual(artifact["runtime_checks"], "enabled")
            self.assertEqual(artifact["sha256"], hashlib.sha256(program.read_bytes()).hexdigest())
            for check in ("startup", "execution", "translation_validation"):
                self.assertEqual(artifact[check], "not-run")

    def build_library(self, definition):
        library = self.work / "lib version.so"
        run("gcc", "-shared", "-fPIC", "-x", "c", "-", "-o", library,
            input=f"#include <stdint.h>\n{definition}", check=True)
        return library

    def test_runtime_library(self):
        library = self.build_library("uint32_t wgpuGetVersion(void){return UINT32_MAX;}")
        run(self.tool, "runtime", ROOT / "examples/wgpu_version.gilt", "--backend", "c",
            "--library", library, "--out", self.out, check=True)
        self.assertEqual(run(self.out / "program", check=True).stdout, "4294967295\n")
        report = json.loads((self.out / "build.json").read_bytes())
        self.assertEqual(report["source_proof"]["status"], "not-run")

    def test_runtime_library_arguments(self):
        library = self.build_library("uint32_t mix(uint32_t a,uint32_t b){return 10*a+b;}")
        self.source.write_text("""program {
            extern mix(u32, u32) u32;
            let x = arg(1);
            let result = mix(x, 3);
            result = mix(4, result);
            print(result);
        }""")
        run(self.tool, "runtime", self.source, "--library", library, "--out", self.out, check=True)
        self.assertEqual(run(self.out / "program", "2", check=True).stdout, "63\n")
        overflow = run(self.out / "program", "4294967296")
        self.assertEqual((overflow.returncode, overflow.stdout), (2, ""))
        self.assertIn("mix argument 1 out of u32 range: 4294967296", overflow.stderr)

    def test_runtime_library_rejections(self):
        library = self.build_library("unsigned readValue(void){return 0;}")
        link = ("--library", library)
        source = "program { extern readValue() u32; let x = readValue(); assert(x == 1); }"
        for program, flags, reason in [
            (source, ("--library", self.work / "missing.so"), "missing.so"),
            (source.replace("readValue", "missingSymbol"), link, "missingSymbol"),
            (source, (), "at bytes 17..26: readValue: use runtime --backend c --library"),
            (source, (*link, "--backend", "direct"), "--backend c"),
            (source, (*link, "--verify"), "cannot verify external calls"),
            (source, ("--verify",), "without --verify"),
            (source.replace("u32", "u64"), link, "unsupported external signature"),
            (source.replace("() u32", "(ptr) u32"), link, "unsupported external signature"),
            (source.replace("() u32", "(u32) u32"), link, "expected 1 u32"),
            (source.replace("= readValue()", "= readValue(1)"), link, "expected 0 u32"),
            (source.replace("= readValue()", "= readValue() + 1"), link,
             "at bytes 42..51: readValue: assign the result"),
            (source.replace("let x", "extern readValue(u32) u32; let x"), link, "duplicate"),
        ]:
            with self.subTest(program=program, flags=flags):
                self.source.write_text(program)
                result = run(self.tool, "runtime", self.source, *flags, "--out", self.out)
                self.assertEqual(result.returncode, 2, result)
                self.assertIn(reason, result.stderr)
                self.assertFalse(self.out.exists())

    def test_runtime_rejects_native_services(self):
        for service, body in [
            ("store", ""),
            ("tcp", ""),
            ("store", "let frame=store.memfd(1);"),
            ("tcp", "import std.v1.clock; import std.v1.store; let frame=store.create(1); "
             "let sealed=store.seal(frame); let end=clock.deadline_ns(10); "
             "let peer=tcp.connect(1,80,end); "
             "let sent=tcp.write(peer,frame,0,sealed.count,end);"),
        ]:
            self.source.write_text(f"program {{ import std.v1.{service}; {body} }}")
            for backend in ("direct", "c"):
                with self.subTest(service=service, body=body, backend=backend):
                    result = run(self.tool, "runtime", self.source, "--backend", backend, "--out", self.out)
                    self.assertEqual(result.returncode, 2, result)
                    self.assertFalse(self.out.exists())
                    self.assertEqual(
                        result.stderr,
                        f"gilt: {self.source}: unsupported runtime service at bytes 17..{24+len(service)}: "
                        f"std.v1.{service} requires the Cargo compiler with the native C backend\n",
                    )

    def test_runtime_option_values(self):
        self.source.write_text("program { assert(1); }")
        for source in ("", "--verify"):
            with self.subTest(source=source):
                result = run(self.tool, "runtime", source, "--out", self.out, cwd=self.work)
                self.assertEqual(result.returncode, 2, result)
                self.assertEqual(result.stderr, "gilt: expected a value for SOURCE\n")
                self.assertFalse(self.out.exists())
        for flag in ("--out", "--backend", "--baseline", "--library"):
            for value in ((), ("",), ("--verify",)):
                with self.subTest(flag=flag, value=value):
                    result = run(self.tool, "runtime", self.source, flag, *value, cwd=self.work)
                    self.assertEqual(result.returncode, 2, result)
                    self.assertEqual(result.stderr, f"gilt: expected a value for {flag}\n")
                    self.assertEqual(set(self.work.iterdir()), {self.source})

    def test_malformed_runtime_options(self):
        self.source.write_text("program { assert(1); }")
        for options in [
            ("--verify", "--verify"),
            ("--out", self.out, "--out"),
            ("--backend", "unknown", "--out", self.out),
            ("--baseline", self.trusted, "--out", self.out),
            ("--verify", "--unknown"),
        ]:
            with self.subTest(options=options):
                result = run(self.tool, "runtime", self.source, *options, cwd=self.work)
                self.assertEqual(result.returncode, 2, result)
                self.assertIn("expected runtime SOURCE", result.stderr)
                self.assertEqual(set(self.work.iterdir()), {self.source})

    def test_reviewed_assignments(self):
        driver = self.tool
        reviewed = """program {
            let x = arg(1);
            let y = 0;
            if x < 10 { y = x; } else { y = 10; }
            assert(y == 10 || y == x + 1);
            print(y);
        }"""
        self.trusted.write_text(reviewed)
        repaired = reviewed.replace("y = x;", "y = x + 1;")
        self.source.write_text(repaired)
        verify = ("--verify", "--baseline", self.trusted)
        command = (driver, "runtime", self.source)
        proof = json.loads(run(*command, *verify, check=True).stdout)
        self.assertEqual(proof["status"], "passed")
        self.assertEqual(proof["obligations"], 3)
        self.assertEqual(proof["baseline_sha256"], hashlib.sha256(self.trusted.read_bytes()).hexdigest())
        for backend in ("c", "direct"):
            for options in ((), verify):
                out = self.work / f"{backend}-{len(options)}"
                run(*command, *options, "--backend", backend, "--out", out, check=True)
                report = json.loads((out / "build.json").read_bytes())
                self.assertEqual(report["source_proof"]["status"], "passed" if options else "not-run")
                if options:
                    self.assertEqual(report["baseline_sha256"], proof["baseline_sha256"])
                    self.assertEqual(report["source_proof"], proof)
                self.assertEqual(report["artifacts"][0]["runtime_checks"], "enabled")
                program = out / "program"
                for x, expected in [(0, 1), (8, 9), (9, 10), (MAX, 10)]:
                    self.assertEqual(run(program, str(x), check=True).stdout, f"{expected}\n")
                for args in [(), ("bad",), (str(MAX + 1),)]:
                    failed = run(program, *args)
                    self.assertEqual((failed.returncode, failed.stdout), (2, ""), failed)
        for candidate, reason in [
            (repaired.replace("y = x + 1;", f"y = x + {MAX};"), "overflow"),
            (reviewed, "assertion"),
            (repaired.replace("x < 10", "x < 9"), "runtime baseline"),
            (repaired.replace("y = x + 1;", "y = arg(1) + 1;"), "runtime baseline"),
            (repaired.replace("let y = 0", "let y = 1"), "runtime baseline"),
            (repaired.replace("y == 10", "1"), "runtime baseline"),
        ]:
            self.source.write_text(candidate)
            result = run(*command, *verify, "--out", self.out)
            self.assertEqual(result.returncode, 2, result)
            self.assertIn(reason, result.stderr)
            if reason == "overflow":
                self.assertIn(f"at byte {candidate.index('+')}", result.stderr)
                self.assertRegex(result.stderr, r"arg\(1\)=[1-9]\b")
            if reason == "assertion":
                self.assertRegex(result.stderr, r"arg\(1\)=[0-9]\b")
            self.assertFalse(self.out.exists())
        self.source.write_text(repaired)
        same = run(*command, "--verify", "--baseline", self.source)
        self.assertEqual(same.returncode, 2)
        self.assertIn("separate", same.stderr)

    def test_reviewed_array_loop(self):
        reviewed = (ROOT / "examples/array_fill.gilt").read_text()
        self.trusted.write_text(reviewed)
        self.source.write_text(reviewed)
        command = (self.tool, "runtime", self.source)
        verify = ("--verify", "--baseline", self.trusted)
        proof = json.loads(run(*command, *verify, check=True).stdout)
        self.assertEqual(proof["status"], "passed")
        self.assertEqual(proof["baseline_sha256"], hashlib.sha256(reviewed.encode()).hexdigest())
        for backend in ("c", "direct"):
            for options in ((), verify):
                out = self.work / f"{backend}-{len(options)}"
                run(*command, *options, "--backend", backend, "--out", out, check=True)
                program = out / "program"
                for count, probe, expected in [(0, 0, 0), (1, 0, 1), (255, 255, 0),
                                               (256, 255, 256), (257, 256, 0)]:
                    self.assertEqual(run(program, str(count), str(probe), check=True).stdout,
                                     f"{expected}\n")
                self.assertEqual(run(program, "256", "bad").returncode, 2)

    def test_native_successor_after_emitter_faults(self):
        with patch.object(sys, "path", [str(ROOT / "scripts"), *sys.path]):
            import check_reference
            import installed_workflows as workflows

        stage = shutil.copytree(self.tool.parent, self.work / "stage", symlinks=True)
        for _, (case,) in check_reference.native_cases():
            if case.backend == "c":
                emitter, source, args = "compiler", '"$1"', '"$fault" "$2"'
            else:
                emitter, source, args = "elf", '"$2"', '"$1" "$fault"'
            tool = stage / emitter
            if not (stage / f"{emitter}.real").exists():
                tool.rename(stage / f"{emitter}.real")
            for emitted in (0, MAX - 1, MAX):
                with self.subTest(command=case.command, emitted=emitted):
                    tool.write_text('#!/bin/sh\nset -eu\nfault="$0.input"\n'
                                    f'sed "s/{MAX}/{emitted}/" {source} > "$fault"\n'
                                    f'exec "$0.real" {args}\n')
                    tool.chmod(0o755)
                    rows = workflows.observe(stage / "gilt-driver", [case], "installed", None)
                    row, = rows
                    self.assertEqual(row["exit"], 0, row)
                    self.assertTrue(row["unchanged"])
                    proof = row["manifest"]["source_proof"]
                    self.assertEqual(proof["status"], "passed" if "--verify" in case.command else "not-run")
                    self.assertEqual(row["results"]["0"], [0, "1\n", ""])
                    expected = [0, f"{emitted}\n"] if emitted else [2, ""]
                    self.assertEqual(row["results"][str(MAX)][:2], expected)
                    self.assertEqual(workflows.matches(rows, [case]), emitted == MAX)
                    if emitted == MAX - 1:
                        detail = check_reference.failure("installed", case, row, "installed")
                        self.assertIn(f"input {MAX}: expected '{MAX}\\n', actual '{MAX-1}\\n'", detail)

    def test_verified_loop_guards_after_emitter_faults(self):
        reviewed = """program {
            let x = 10001;
            let remaining = 10005;
            let done = 0;
            while done == 0
                invariant x <= 10003 && (done != 0 || remaining == 10005);
                decreases remaining;
            {
                x = 10002;
                remaining = 10004;
                done = 1;
            }
            print(x);
        }"""
        self.trusted.write_text(reviewed)
        self.source.write_text(reviewed)
        stage = shutil.copytree(self.tool.parent, self.work / "stage", symlinks=True)
        command = (stage / "gilt-driver", "runtime", self.source, "--verify",
                   "--baseline", self.trusted)
        proof = json.loads(run(*command, check=True).stdout)
        self.assertEqual(proof["status"], "passed")
        self.assertEqual(proof["baseline_sha256"], hashlib.sha256(reviewed.encode()).hexdigest())
        for backend, emitter, source, args in [
            ("c", "compiler", '"$1"', '"$fault" "$2"'),
            ("direct", "elf", '"$2"', '"$1" "$fault"'),
        ]:
            tool = stage / emitter
            tool.rename(stage / f"{emitter}.real")
            for guard, before, after in [
                ("control", 10002, 10003),
                ("entry", 10001, 10006),
                ("preservation", 10002, 10006),
                ("strict decrease", 10004, 10005),
            ]:
                with self.subTest(backend=backend, guard=guard):
                    tool.write_text('#!/bin/sh\nset -eu\nfault="$0.input"\n'
                                    f'sed "s/{before}/{after}/" {source} > "$fault"\n'
                                    f'exec "$0.real" {args}\n')
                    tool.chmod(0o755)
                    out = self.work / f"{backend}-{before}-{after}"
                    run(*command, "--backend", backend, "--out", out, check=True)
                    report = json.loads((out / "build.json").read_text())
                    self.assertEqual(report["source_proof"], proof)
                    result = run(out / "program")
                    expected = (0, "10003\n") if guard == "control" else (2, "")
                    self.assertEqual((result.returncode, result.stdout), expected, result)
        self.assertEqual(self.trusted.read_text(), reviewed)
        self.assertEqual(self.source.read_text(), reviewed)

    def test_loop_failures_and_repair(self):
        reviewed = """program {
            let n = arg(1) % 5;
            let a[4];
            let i = 0;
            let j = 0;
            while i < n
                invariant i <= n && j <= 4;
                decreases n - i;
            {
                j = i;
                a[j] = 9;
                j = 1;
                i = i + 1;
            }
            assert(i == n);
            if n { print(a[n - 1]); }
        }"""
        self.trusted.write_text(reviewed)
        command = (self.tool, "runtime", self.source)
        verify = ("--verify", "--baseline", self.trusted)
        for backend in ("c", "direct"):
            build = ("--backend", backend, "--out", self.out)
            for old, new, reason, token in [
                ("j = 1", "j = 5", "loop invariant after an iteration", "invariant"),
                ("j = i", "j = i + 1", "array bounds", "a[j]"),
                ("i + 1", "i + 0", "strict decrease", "decreases"),
            ]:
                candidate = reviewed.replace(old, new)
                self.source.write_text(candidate)
                failed = run(*command, *verify, *build)
                self.assertEqual(failed.returncode, 2, failed)
                self.assertIn(reason, failed.stderr)
                self.assertIn(f"at byte {candidate.index(token)}", failed.stderr)
                self.assertIn("arg(1)=", failed.stderr)
                self.assertFalse(self.out.exists())
                run(*command, *build, check=True)
                trapped = run(self.out / "program", "4")
                self.assertEqual((trapped.returncode, trapped.stdout), (2, ""), trapped)
                shutil.rmtree(self.out)
            for old, new in [("i <= n", "1"), ("n - i", "n"), ("a[j]", "a[i]")]:
                self.source.write_text(reviewed.replace(old, new))
                failed = run(*command, *verify, *build)
                self.assertEqual(failed.returncode, 2)
                self.assertIn("runtime baseline", failed.stderr)
                self.assertFalse(self.out.exists())
            self.source.write_text(reviewed)
            run(*command, *verify, *build, check=True)
            self.assertEqual(run(self.out / "program", "4", check=True).stdout, "9\n")
            self.assertEqual(self.trusted.read_text(), reviewed)
            shutil.rmtree(self.out)

    def test_runtime_models_are_unconfirmed(self):
        for program, reason in [
            ("""program {
                let x = arg(1);
                let i = 0;
                while i < 4 invariant i <= 4; decreases 4 - i; { i = i + 2; }
            }""", "loop invariant after an iteration"),
            ("program { let a[2]; let x = arg(1); print(a[x]); }", "array bounds"),
        ]:
            self.source.write_text(program)
            failed = run(self.tool, "runtime", self.source, "--verify")
            self.assertEqual(failed.returncode, 2)
            self.assertIn(reason, failed.stderr)
            self.assertIn("abstract model (not replayed): arg(1)=", failed.stderr)

    def test_loop_entry_and_read_bounds(self):
        source = """program {
            let rank16 = 2;
            let a[2];
            while rank16 > 0
                invariant rank16 <= 2;
                decreases rank16;
            {
                rank16 = rank16 - 1;
                a[rank16] = rank16;
            }
            print(a[rank16]);
        }"""
        command = (self.tool, "runtime", self.source, "--verify",
                   "--out", self.out)
        for edit, reason, token in [
            (source.replace("<= 2", "< 2"), "loop invariant on entry", "invariant"),
            (source.replace("print(a[rank16]", "print(a[2]"), "array bounds", "a[2]);"),
        ]:
            self.source.write_text(edit)
            failed = run(*command)
            self.assertEqual(failed.returncode, 2)
            self.assertIn(f"{reason} at byte {edit.index(token)}", failed.stderr)
            self.assertFalse(self.out.exists())
        self.source.write_text(source)
        run(*command, check=True)
        self.assertEqual(run(self.out / "program", check=True).stdout, "0\n")

    def test_runtime_arithmetic_paths(self):
        command = (self.tool, "runtime", self.source, "--verify")
        self.source.write_text("""program {
            let x = arg(1);
            if x != 0 && 100 / x > 0 {
                x = (x - 1) * 2;
                emit(x);
            } else { print("outside"); }
            assert(x == 0 || x % 2 < 2);
        }""")
        run(*command, "--backend", "direct", "--out", self.out, check=True)
        program = self.out / "program"
        for x, expected in [(0, b"outside\n"), (1, b"\0"), (100, b"\xc6"), (MAX, b"outside\n")]:
            self.assertEqual(subprocess.check_output([program, str(x)]), expected)
        for expression, message in [("x - 1", "underflow"), ("x * 2", "overflow"),
                                    ("1 / x", "nonzero divisor"), ("1 % x", "nonzero divisor"),
                                    ("x", "byte range")]:
            self.source.write_text(f"program {{ let x = arg(1); emit({expression}); }}")
            result = run(*command)
            self.assertEqual(result.returncode, 2, result)
            self.assertIn(message, result.stderr)

    def test_runtime_requires_complete_proof(self):
        driver = self.tool
        command = (driver, "runtime", self.source, "--verify", "--out", self.out)
        for body in ("let x = arg(arg(1)); assert(x == x);",
                     "while 1 { assert(1); }", "let a[]; assert(a[0] == 0);",
                     "lines(1) { assert(length > 0); }"):
            self.source.write_text("program { " + body + " }")
            result = run(*command, env=dict(os.environ, CC="/missing", GILT_Z3="/missing"))
            self.assertEqual(result.returncode, 2, result)
            self.assertIn("unsupported runtime verification", result.stderr)
            self.assertFalse(self.out.exists())
        self.source.write_text("program { assert(1); assert(2); }")
        solver = self.work / "solver"
        for answers in (None, "unsat", "unknown\\nunsat", "unsat\\nunsat\\nunsat"):
            if answers:
                solver.write_text("#!/bin/sh\nif [ \"$1\" = -version ]; then echo 'Z3 version fixture'; "
                                  f"else cat >/dev/null; printf '{answers}\\n'; fi\n")
                solver.chmod(0o700)
            result = run(*command, env=dict(os.environ, GILT_Z3=str(solver)))
            self.assertEqual(result.returncode, 2, result)
            self.assertIn("Z3" if answers is None else "solver", result.stderr)
            self.assertFalse(self.out.exists())

    def test_imperative_diagnostics(self):
        driver = self.tool
        for backend in ("c", "direct"):
            command = (driver, "runtime", self.source, "--backend", backend, "--out", self.out)

            def reject(message, **options):
                previous = {p.name: p.read_bytes() for p in self.out.glob("*")}
                result = run(*command, env=dict(os.environ, **options))
                self.assertEqual(result.returncode, 2, result)
                self.assertIn(f"{self.source}: {message}", result.stderr)
                if previous:
                    self.assertEqual({p.name: p.read_bytes() for p in self.out.iterdir()}, previous)
                else:
                    self.assertFalse(self.out.exists())

            self.source.unlink(missing_ok=True)
            reject("cannot read runtime source")
            self.source.write_text("// café\nprogram { unsupported(7); }")
            reject("unsupported token at bytes 19..30: unsupported")
            self.source.write_text("fn answer()->u8 { 42 }")
            reject("unsupported token at bytes 0..2: fn")
            self.source.write_text('program { write("' + "a"*65535 + '"); }')
            if backend == "direct":
                reject("instruction storage exhausted")
            else:
                reject("invalid runtime source or compact source storage exhausted")
            self.source.write_text("program { print(7); }")
            reject("token storage exhausted at bytes 10..15", GILT_TOKEN_BYTES="8")
            if backend == "c":
                reject("incomplete [missing-dependency]: missing C compiler: set CC or install gcc",
                       CC=str(self.work / "absent"))
                reject("compiler produced no executable", CC="/bin/true")
            run(*command, env=dict(os.environ, GILT_TOKEN_BYTES="18"), check=True)
            self.assertEqual(run(self.out / "program", check=True).stdout, "7\n")
            self.source.write_text("program { print(8); }")
            reject("cannot publish runtime output")
            self.assertEqual(run(self.out / "program", check=True).stdout, "7\n")
            shutil.rmtree(self.out)
        failed = run(driver, "runtime", self.source, "--verify", "--out", self.out)
        self.assertEqual(failed.returncode, 2)
        self.assertIn("unsupported", failed.stderr)
        self.assertFalse(self.out.exists())

    @unittest.skipUnless(platform.system() == "Linux" and platform.machine() == "x86_64",
                         "requires Linux x86-64")
    def test_trial_stage_inputs(self):
        from unittest.mock import patch
        with patch.object(sys, "path", [str(ROOT / "scripts"), *sys.path]):
            from linux_manifest import BOOTSTRAP_FILES, digest
            from release_hosts import check_stage_inputs

        bootstrap = self.work / "bootstrap"
        bootstrap.mkdir()
        entries = {}
        for name in BOOTSTRAP_FILES:
            source = ROOT / "bootstrap" / name
            if not source.exists():
                source = ROOT / "src" / name
            if name == "http.c":
                source = ROOT / "src/runtime/http.c"
            if name == "json.js":
                source = ROOT / "src/web/json.js"
            shutil.copyfile(source, bootstrap / name)
            entries[f"bootstrap/{name}"] = {"sha256": digest(source)}

        stage = shutil.copytree(self.root / "first", self.work / "stage")
        self.assertEqual(check_stage_inputs(stage, bootstrap, entries),
                         check_stage_inputs(self.tool.parent, bootstrap, entries))
        for path in stage.iterdir():
            if f"bootstrap/{path.name}" in entries:
                with self.subTest(input=path.name):
                    data = path.read_bytes()
                    path.write_bytes(data + b"x")
                    with self.assertRaisesRegex(ValueError, path.name):
                        check_stage_inputs(stage, bootstrap, entries)
                    path.write_bytes(data)

        io = stage / "native_io.c"
        original = io.read_bytes()
        io.write_bytes(original.replace(b"longjmp(failure, 1)", b"longjmp(failure, 2)"))
        with self.assertRaisesRegex(ValueError, "native_io.c"):
            check_stage_inputs(stage, bootstrap, entries)
        for name in ("native_io.c", "native_strings.h", "native_strings.c"):
            part = bootstrap / name
            data = part.read_bytes()
            with self.subTest(name=name):
                io.write_bytes(original.replace(data, data + b"x"))
                with self.assertRaisesRegex(ValueError, "native_io.c"):
                    check_stage_inputs(stage, bootstrap, entries)
                part.write_bytes(data + b"x")
                with self.assertRaisesRegex(ValueError, name):
                    check_stage_inputs(stage, bootstrap, entries)
                part.write_bytes(data)
        io.write_bytes((bootstrap / "native_io.c").read_bytes())
        with self.assertRaisesRegex(ValueError, "native_io.c"):
            check_stage_inputs(stage, bootstrap, entries)

    def test_fixed_point_and_runtime(self):
        def contents(path):
            return {f.name: f.read_bytes() for f in path.iterdir()}
        self.assertEqual(contents(self.root / "first"), contents(self.root / "second"))
        self.source.write_text("program { emit(0); emit(255); print(5*7); }")
        run(self.tool, "runtime", self.source, "--out", self.out, check=True)
        report = json.loads((self.out / "build.json").read_bytes())
        self.assertEqual(report["source_proof"]["status"], "not-run")
        self.assertIsNone(report["baseline_sha256"])
        artifact, = report["artifacts"]
        for check in ("startup", "execution", "translation_validation"):
            self.assertEqual(artifact[check], "not-run")
        self.assertEqual(subprocess.check_output([self.out / "program"]), b"\0\xff35\n")
        run(self.tool, "prove", ROOT / "examples/recovery.gilt", check=True)

    def test_nested_runtime_arguments(self):
        self.source.write_text("program {print(arg(arg(1) + 1));}")
        run(self.tool, "runtime", self.source, "--backend", "c", "--out", self.out, check=True)
        program = self.out / "program"
        self.assertEqual(run(program, "2", "7", "41", check=True).stdout, "41\n")
        self.assertEqual(run(program, "2", "7", "bad").returncode, 2)

    def test_scalar_semantics(self):
        for example in ("native", "counter"):
            run(self.tool, "prove", ROOT / f"examples/{example}.gilt", check=True)
        self.source.write_text("""
        fn guard(x:u8)->u8 requires x!=0; requires 255/x>0;
          ensures result==x; ensures (0-7)/3 == 0-2; ensures (0-7)%3 == 0-1; { x }
        fn safe(x:u8)->bool ensures result; { x==0 || guard(x)==x }
        test first { safe(0) && safe(1) && safe(255) }
        """)
        self.trusted.write_bytes(self.source.read_bytes())
        self.build(check=True)
        self.assertEqual(run(self.out / "program", input="1 0\n1 255\n", check=True).stdout, "1\n1\n")
        self.assertEqual(run(self.out / "program", input="1 256\n").returncode, 4)
        self.assertNotEqual(self.build().returncode, 0)
        run("node", self.out / "program.mjs", check=True)

    def project_fixture(self):
        nested = self.work / "src/sub"
        nested.mkdir(parents=True)
        manifest = {"edition": 1, "sources": ["src", "src/sub/main.gilt"],
                    "lint": {"denyImplementationComments": False},
                    "verify": {"contracts": "contracts.json", "proof": "required",
                               "denyWarnings": True, "examples": {"src/helper.gilt": "tests"}}}
        (self.work / "gilt.json").write_text(json.dumps(manifest))
        main = nested / "main.gilt"
        main.write_text("fn a(x:u8)->u8 { missing(x) }")
        (nested.parent / "helper.gilt").write_text("fn missing(x:u8)->u8 { x }")
        (nested / ".hidden.gilt").write_text("invalid")
        self.source.write_text("invalid")
        return nested

    def test_workspace_preview(self):
        manifest = self.work / "modules.json"
        manifest.write_text(json.dumps([
            {"file": "dep.gilt"}, {"file": "input.gilt", "imports": [0]},
            {"file": "caller.gilt", "imports": [1]}, {"file": "other.gilt"},
            {"file": "outer.gilt", "imports": [2]}]))
        dep = self.work / "dep.gilt"
        original = "fn value(x:u8)->u8 { step(x) }\n"
        self.source.write_text(original)
        (self.work / "caller.gilt").write_text("fn caller()->u8 { value(1) }")
        (self.work / "outer.gilt").write_text("fn outer()->u8 { caller() }")
        (self.work / "other.gilt").write_text("fn other()->bool { true }")
        baseline = self.work / "trusted.json"
        baseline.write_text(json.dumps({
            "schema_version": 1, "semantics": "proof-pure-unsigned-v2",
            "functions": {"value": {"parameters": [["x", "u8"]], "returns": "u8",
                                    "requires": [], "ensures": []}}}))
        driver = self.tool

        def preview(*options):
            return run(driver, "preview", self.source, "--function", "value", "--baseline",
                       baseline, "--expect", hashlib.sha256(self.source.read_bytes()).hexdigest(),
                       "--workspace", manifest, "--json", *options)

        for dependency, bodies, failures in [
                ("fn step(x:u8)->u8 { x }", ["x"], [False]),
                ("fn step(x:u8)->u8 { x }", ["missing(x)", "step(x)"], [True, False]),
                ("fn step(x:u8)->bool { true }", ["step(x)", "x"], [True, False])]:
            dep.write_text(dependency)
            before = {p: p.read_bytes() for p in self.work.iterdir()}
            result = preview(*itertools.chain.from_iterable(("--body", b) for b in bodies))
            self.assertEqual((result.returncode, result.stderr), (int(any(failures)), ""), result)
            self.assertEqual(before, {p: p.read_bytes() for p in self.work.iterdir()})
            report = json.loads(result.stdout)
            self.assertEqual(report["affected_modules"], ["input.gilt", "caller.gilt", "outer.gilt"])
            self.assertEqual(report["affected"], ["value"])
            self.assertEqual(report["proof_attempts"], 0)
            for attempt, body, failed in zip(report["attempts"], bodies, failures, strict=True):
                with tempfile.TemporaryDirectory() as tmp:
                    clean = shutil.copytree(self.work, Path(tmp) / "clean")
                    text = original.replace("step(x)", body)
                    (clean / self.source.name).write_text(text)
                    for tool in (self.reference(), driver):
                        checked = run(tool, "workspace", clean / manifest.name, input="")
                        self.assertEqual(checked.returncode, int(failed), checked)
                        self.assertEqual(attempt["workspace"], json.loads(checked.stdout))
                    self.assertEqual(attempt["candidate_sha256"], hashlib.sha256(text.encode()).hexdigest())
                    self.assertEqual(attempt["status"], "invalid" if failed else "proof-pending")
                    if failed:
                        self.assertEqual(attempt["diagnostics"][0]["code"],
                                         "name" if body == "missing(x)" else "type")
                        self.assertEqual(attempt["diagnostics"][0]["start"], text.index(body))
                        self.assertEqual(attempt["diagnostics"][0]["message"], attempt["workspace"]["errors"]["1"])
        dep.write_text("fn step(x:u8)->u8 { x }")
        before = {p: p.read_bytes() for p in self.work.iterdir()}
        refused = preview("--body", "x", "--prove")
        self.assertEqual(refused.returncode, 2, refused)
        self.assertEqual(json.loads(refused.stdout)["diagnostics"][0]["code"], "unsupported-proof")
        self.assertEqual(before, {p: p.read_bytes() for p in self.work.iterdir()})
        self.source.write_text("fn value(x:u8)->bool { step(x) == 0 }\n")
        before = {p: p.read_bytes() for p in self.work.iterdir()}
        for body in ("missing(x)", "true"):
            changed = preview("--body", body)
            self.assertEqual(changed.returncode, 1, changed)
            report = json.loads(changed.stdout)
            self.assertNotIn("attempts", report)
            self.assertEqual(report["diagnostics"][0]["code"], "contract-changed")
            self.assertEqual(before, {p: p.read_bytes() for p in self.work.iterdir()})

    def test_static_preview_scope(self):
        source = self.source
        original = "fn value(x:u8)->u8 { x } fn caller(x:u8)->u8 { value(x) }"
        source.write_text(original)
        trusted = self.work / "trusted.json"
        trusted.write_text(json.dumps({
            "schema_version": 1, "semantics": "proof-pure-unsigned-v2",
            "functions": {name: {"parameters": [["x", "u8"]], "returns": "u8",
                                 "requires": [], "ensures": []} for name in ("value", "caller")}}))
        args = ("preview", source, "--function", "value", "--baseline", trusted, "--expect",
                hashlib.sha256(original.encode()).hexdigest())
        reports = []
        for tool in (self.reference(), self.tool):
            result = run(tool, *args, "--body", "x } test extra { true", "--body", "x + 1",
                         "--body", "x +", "--body", "missing", "--json")
            self.assertEqual(result.returncode, 1, result)
            report = json.loads(result.stdout)
            self.assertEqual(report["affected"], ["caller", "value"])
            self.assertEqual(report["attempts"][0]["diagnostics"][0]["code"], "preview-scope")
            self.assertEqual(report["attempts"][1]["status"], "proof-pending")
            stale = run(tool, *args[:-1], "stale", "--body", "x")
            self.assertEqual(stale.returncode, 1, stale)
            self.assertEqual(json.loads(stale.stdout)["diagnostics"][0]["code"], "stale-source")
            self.assertEqual(source.read_text(), original)
            reports.append((report, json.loads(stale.stdout)))
        self.assertEqual(*reports)

    def test_preview_checks_original_contract_before_invalid_edit(self):
        self.source.write_text("fn value(x:u8)->u8 ensures result == 0; { x }")
        self.trusted.write_text(json.dumps({
            "schema_version": 1, "semantics": "proof-pure-unsigned-v2",
            "functions": {"value": {"parameters": [["x", "u8"]], "returns": "u8",
                                    "requires": [], "ensures": []}}}))
        before = {p: p.read_bytes() for p in self.work.iterdir()}
        for tool in (self.reference(), self.tool):
            result = run(tool, "preview", self.source, "--function", "value", "--baseline",
                         self.trusted, "--expect", hashlib.sha256(before[self.source]).hexdigest(),
                         "--body", "missing(x)", "--json")
            self.assertEqual(result.returncode, 1, result)
            report = json.loads(result.stdout)
            self.assertNotIn("attempts", report)
            self.assertEqual(report["diagnostics"][0]["code"], "contract-changed")
            self.assertEqual(before, {p: p.read_bytes() for p in self.work.iterdir()})

    def test_workspace_direct_imports(self):
        nested = self.project_fixture()
        manifest = self.work / "modules.json"
        modules = [{"file": "src/helper.gilt"}, {"file": "bridge", "imports": [0]},
                   {"file": "src/sub/main.gilt", "imports": [1]}]
        (self.work / "bridge").write_text("fn via(x:u8)->u8 { missing(x) }")
        for tool in (self.reference(), self.tool):
            for imports, errors in [([1], {"2": "unknown function `missing`"}), ([0, 1], {})]:
                modules[2]["imports"] = imports
                manifest.write_text(json.dumps(modules))
                result = run(tool, "workspace", manifest, cwd=nested, input="")
                self.assertEqual(result.returncode, int(bool(errors)), result.stderr)
                self.assertEqual(json.loads(result.stdout), {
                    "checked": 3, "errors": errors, "typechecked": not errors, "proved": False})
            isolated = run(tool, "check", "--json", cwd=nested)
            self.assertEqual(isolated.returncode, 1)
            self.assertIn("unknown function", isolated.stdout)

    def test_workspace_notifications(self):
        manifest = self.work / "modules.json"
        manifest.write_text(json.dumps([
            {"file": "a"}, {"file": "b", "imports": [0]},
            {"file": "c", "imports": [1]}, {"file": "d"}]))
        a, b, c, d = (self.work / name for name in "abcd")
        original = "fn f(x:u8)->u8 { x }"
        caller = "fn g(x:u8)->u8 { f(x) }"
        c.write_text("fn h(x:u8)->u8 { g(x) }")
        d.write_text("fn independent()->bool { true }")
        blocked = {"2": "dependency failed"}
        missing = {"1": "unknown function `f`", **blocked}
        for tool in (self.reference(), self.tool):
            (self.work / "initial").write_text(original)
            a.unlink(missing_ok=True)
            a.symlink_to("initial")
            b.write_text(caller)
            command = (tool, "workspace", manifest)
            with subprocess.Popen(command, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                  text=True) as server:
                def check(changes, checked, errors):
                    if changes is not None:
                        print(json.dumps(changes), file=server.stdin, flush=True)
                    reply = server.stdout.readline()
                    self.assertTrue(reply, changes)
                    expected = {"checked": checked, "errors": errors,
                                "typechecked": not errors, "proved": False}
                    self.assertEqual(json.loads(reply), expected)
                    fresh = run(*command, input="")
                    if a.exists():
                        self.assertEqual(fresh.returncode, int(bool(errors)), fresh.stderr)
                        self.assertEqual(json.loads(fresh.stdout), {**expected, "checked": 4})
                    else:
                        self.assertEqual(fresh.returncode, 2)
                        self.assertEqual(fresh.stdout, "")

                check(None, 4, {})
                a.write_text("fn f(y:u8)->u8 { 1 }")
                check([0, 0], 1, {})
                a.write_text(original + "\nfn extra()->bool { true }")
                check([0], 2, {})
                a.write_text("fn f(x:u8)->bool { true }")
                check([0], 3, {"1": "expected `u8`, found `bool`", **blocked})
                a.write_text("fn other(x:u8)->u8 { x }")
                check([0], 2, missing)
                check([], 0, missing)
                check([3], 1, missing)
                b.write_text("fn g(x:u8)->u8 { x }")
                check([1], 2, {})
                b.write_text(caller)
                check([1], 2, missing)
                b.write_text("fn g(x:u8)->u8 { other(x) }")
                check([1], 2, {})
                a.write_text(original)
                b.write_text(caller)
                check([1, 0, 1], 2, {})
                a.unlink()
                check([0], 3, {"0": "No such file or directory (os error 2)",
                               "1": "dependency failed", **blocked})
                a.write_text(original)
                check([0], 3, {})
                server.stdin.close()
                self.assertEqual(server.wait(timeout=10), 0)

    def test_workspace_notification_input(self):
        manifest = self.work / "modules.json"
        manifest.write_text('[{"file":"a"}]')
        (self.work / "a").write_text("fn f()->bool { absent() }")
        for tool in (self.reference(), self.tool):
            for change in ["[1]", "[-1]", "[01]", '["0"]', "0", "[0,]", "", "[0.0]"]:
                result = run(tool, "workspace", manifest, input=change + "\n")
                self.assertEqual(result.returncode, 2, change)
                self.assertEqual(len(result.stdout.splitlines()), 1)
            result = run(tool, "workspace", manifest, input="[]\n[0]")
            self.assertEqual(result.returncode, 1)
            rows = list(map(json.loads, result.stdout.splitlines()))
            self.assertEqual([row["checked"] for row in rows], [1, 0, 1])
            self.assertEqual([row["errors"] for row in rows], [{"0": "unknown function `absent`"}] * 3)

    def test_workspace_dependencies(self):
        manifest = self.work / "modules.json"
        modules = [{"file": "a"}, {"file": "b", "imports": [0]},
                   {"file": "c", "imports": [1]}, {"file": "d", "imports": [0]}]
        (self.work / "a").write_text("""
            fn echo(x:Result<bool,u8>)->Result<bool,u8> { x }
            fn maybe(x:Option<u8>)->Option<u8> { x }
            fn flag(x:u8)->bool requires x>0; { x==1 }
            test local { flag(1) }
        """)
        (self.work / "b").write_text("fn bad()->bool { flag(true) }")
        (self.work / "c").write_text("fn blocked()->bool { true }")
        (self.work / "d").write_text("""
            fn pass(x:Result<bool,u8>)->Result<bool,u8> { echo(x) }
            fn wrap(x:Option<u8>)->Option<u8> { maybe(x) }
            test local { flag(0) }
        """)
        for tool in (self.reference(), self.tool):
            manifest.write_text(json.dumps(modules))
            result = run(tool, "workspace", manifest, input="")
            self.assertEqual(result.returncode, 1, result.stderr)
            mismatch = ("expected `u8`, found `bool`" if tool == self.tool else
                        "incompatible expression types (no implicit integer-width conversions)")
            self.assertEqual(json.loads(result.stdout), {
                "checked": 4, "typechecked": False, "proved": False,
                "errors": {"1": mismatch, "2": "dependency failed"}})
            for bad in [[{"file": "a", "imports": [0]}], [{"file": "a"}, {"file": "./a"}],
                        [{"file": "a", "imports": [1]}, {"file": "b"}],
                        [{"file": "a", "extra": 1}], [{"file": "missing"}],
                        [{"file": "a"}, {"file": "b", "imports": ["0"]}]]:
                manifest.write_text(json.dumps(bad))
                result = run(tool, "workspace", manifest, input="")
                self.assertEqual(result.returncode, 2, bad)
                self.assertEqual(result.stdout, "")

    def test_project_test_selection(self):
        nested = self.project_fixture()
        manifest = self.work / "gilt.json"
        config = json.loads(manifest.read_text())
        del config["verify"]["examples"]
        manifest.write_text(json.dumps(config))
        (nested / "main.gilt").write_text("test one { true } test two { false }")
        (nested.parent / "helper.gilt").write_text("test one { false }")
        for tool in (self.tool, self.reference()):
            listed = run(tool, "test", "--list", "--filter", "::one", cwd=nested, check=True)
            self.assertEqual(listed.stdout, "listed  test  src/helper.gilt::one\n"
                             "listed  test  src/sub/main.gilt::one\ncounted  selection  test\n"
                             "2 selected, 1 filtered out\ntest: passed\n")
            exact = run(tool, "test", "--exact", "src/sub/main.gilt::one", "--json",
                        cwd=nested, check=True)
            self.assertEqual(json.loads(exact.stdout)["results"], [
                {"phase": "test", "id": "src/sub/main.gilt::one", "status": "passed"},
                {"phase": "selection", "id": "test", "status": "counted", "selected": 1,
                 "filtered": 2, "detail": "1 selected, 2 filtered out"}])
            failed = run(tool, "test", "--jsonl", cwd=nested)
            self.assertEqual(failed.returncode, 1)
            events = [json.loads(line) for line in failed.stdout.splitlines()]
            self.assertEqual([row["event"] for row in events], [
                "diagnostic", "result", "result", "diagnostic", "result", "result", "summary"])
            self.assertEqual(events[-1], {"event": "summary", "command": "test", "exit": 1,
                             "rerun": ["gilt", "test", "--jsonl"], "schema_version": 2, "status": "failed"})
            state = self.work / ".gilt/failed.json"
            ids = ["src/helper.gilt::one", "src/sub/main.gilt::two"]
            self.assertEqual(json.loads(state.read_text()), ids)
            retry = run(tool, "test", "--failed", "--list", "--json", cwd=nested, check=True)
            self.assertEqual([row["id"] for row in json.loads(retry.stdout)["results"][:-1]], ids)
            self.assertEqual(json.loads(state.read_text()), ids)
            retry = run(tool, "test", "--failed", cwd=nested)
            self.assertEqual(retry.returncode, 1)
            self.assertIn("2 selected, 1 filtered out", retry.stdout)
            self.assertEqual(run(tool, "test", "--exact", "one", cwd=nested).returncode, 1)
            self.assertEqual(run(tool, "test", "--filter", "one", "--failed", cwd=nested).returncode, 2)

    def test_project_retry_edits(self):
        run(self.reference(), "init", cwd=self.work, check=True)
        case = self.work / "tests/bad.gilt"
        for tool in (self.tool, self.reference()):
            case.write_text("test bad { false }")
            failed = run(tool, "test", "--jsonl", cwd=self.work)
            self.assertEqual(failed.returncode, 1)
            events = [json.loads(row) for row in failed.stdout.splitlines()]
            error = next(row["result"] for row in events if row["event"] == "diagnostic")
            self.assertEqual(error["column"], 12)
            case.write_text("test bad { true }")
            retry = run(tool, "test", "--failed", "--show-output", cwd=self.work, check=True)
            self.assertIn("passed  test  tests/bad.gilt::bad\ntrue\n", retry.stdout)
            case.write_text("test bad { false }")
            self.assertEqual(run(tool, "test", "--exact", "tests/bad.gilt::bad", cwd=self.work).returncode, 1)
            case.unlink()
            removed = run(tool, "test", "--failed", cwd=self.work)
            self.assertEqual(removed.returncode, 1)
            self.assertIn("failed  removed  tests/bad.gilt::bad", removed.stdout)

    def test_retry_preserves_protected_inputs(self):
        run(self.reference(), "init", cwd=self.work, check=True)
        manifest = self.work / "gilt.json"
        original = manifest.read_text()
        state = self.work / ".gilt/failed.json"
        state.parent.mkdir(exist_ok=True)
        (self.work / "alias").symlink_to(state.parent)
        for kind in ("contracts", "examples", "alias", "hardlink"):
            with self.subTest(kind=kind):
                config = json.loads(original)
                state.unlink(missing_ok=True)
                if kind == "examples":
                    config["verify"]["examples"]["src/main.gilt"] = ".gilt/failed.json"
                    state.write_bytes((self.work / "expected.gilt").read_bytes())
                elif kind == "hardlink":
                    os.link(self.work / config["verify"]["contracts"], state)
                else:
                    config["verify"]["contracts"] = ("alias" if kind == "alias" else ".gilt") + "/failed.json"
                    state.write_text("{}")
                manifest.write_text(json.dumps(config))
                before = state.read_bytes()
                result = run(self.tool, "test", cwd=self.work)
                self.assertEqual(state.read_bytes(), before)
                self.assertEqual(result.returncode, 2)

    def test_project_retry_state(self):
        self.source.write_text("test one { false }")
        reference = self.reference()
        for tool in (self.tool, reference):
            command = [tool, "test", self.source, "--edition", "1", "--json"]
            state = self.work / ".gilt/failed.json"
            state.unlink(missing_ok=True)
            self.assertEqual(run(*command, "--failed", cwd=self.work).returncode, 2)
            self.assertEqual(run(*command, cwd=self.work).returncode, 1)
            self.assertEqual(json.loads(state.read_text()), ["input.gilt::one"])
            if os.geteuid() != 0:
                self.source.chmod(0)
                try:
                    incomplete = run(*command, cwd=self.work)
                finally:
                    self.source.chmod(0o600)
                self.assertEqual(incomplete.returncode, 3)
                self.assertEqual(json.loads(incomplete.stdout)["status"], "incomplete")
                self.assertEqual(json.loads(state.read_text()), ["input.gilt::one"])
            self.source.write_bytes(b"\xff")
            malformed = run(*command, cwd=self.work)
            self.check_invalid_utf8(malformed, 0, 1, 1, 1)
            self.assertEqual(json.loads(state.read_text()), ["input.gilt::one"])
            self.source.write_text("test one { false }")
            state.write_text("[")
            self.assertEqual(run(*command, "--failed", cwd=self.work).returncode, 2)

    def test_project_trusted_examples(self):
        run(self.reference(), "init", cwd=self.work, check=True)
        candidate = self.work / "src/main.gilt"
        trusted = self.work / "expected.gilt"
        original = trusted.read_bytes()
        candidate.write_bytes(candidate.read_bytes() + original)
        command = [self.tool, "test", "--json"]
        report = json.loads(run(*command, cwd=self.work, check=True).stdout)
        self.assertEqual([row["id"] for row in report["results"] if row["phase"] == "trusted-example"],
                         ["src/main.gilt::lower_neighbor", "src/main.gilt::upper_neighbor",
                          "src/main.gilt::exact"])
        self.assertEqual(trusted.read_bytes(), original)
        trusted.unlink()
        for replacement in (None, "", "fn fake()->bool { true } test exact { true }"):
            if replacement is not None:
                trusted.write_text(replacement)
            rejected = run(*command, "--filter", "exact", cwd=self.work)
            self.assertNotEqual(rejected.returncode, 0)
            self.assertIn("expected.gilt", rejected.stdout)
        trusted.write_bytes(original)
        candidate.write_text("fn matches_byte(x:u8)->bool { true } test lower_neighbor { true }")
        failed = run(*command, cwd=self.work)
        self.assertEqual(failed.returncode, 1)
        rows = json.loads(failed.stdout)["results"]
        self.assertEqual([(r["phase"], r["status"]) for r in rows
                          if r["id"] == "src/main.gilt::lower_neighbor"],
                         [("test", "passed"), ("trusted-example", "failed")])
        self.assertEqual(trusted.read_bytes(), original)
        candidate.write_text("fn matches_byte(x:u8)->bool { x==7 } test lower_neighbor { true }")
        trusted.write_text("test upper_neighbor { !(matches_byte(8)) }")
        retry = run(*command, "--failed", cwd=self.work)
        self.assertEqual(retry.returncode, 1)
        self.assertIn("removed", retry.stdout)
        self.assertIn("lower_neighbor", retry.stdout)
        trusted.write_bytes(original)
        run(*command, "--failed", cwd=self.work, check=True)

    def test_project_verify_reports(self):
        run(self.reference(), "init", cwd=self.work, check=True)
        plain = self.work / "plain"
        plain.mkdir()
        (plain / "one.gilt").write_text("test one { true }")
        (plain / "gilt.json").write_text(json.dumps({
            "edition": 1, "sources": ["one.gilt"],
            "verify": {"contracts": "review.json", "proof": "required"}}))
        for cmd in ("verify", "check", "test"):
            cwd = plain if cmd == "test" else self.work / "src"
            outputs = []
            for tool in (self.reference(), self.tool):
                def invoke(*args):
                    return run(tool, cmd, *args, cwd=cwd, check=True).stdout

                report = json.loads(invoke("--json"))
                stream = [json.loads(line) for line in invoke("--jsonl").splitlines()]
                summary = dict(report, rerun=["gilt", cmd, "--jsonl"])
                rows = summary.pop("results")
                self.assertEqual(stream[:-1], [
                    {"schema_version": 2, "event": "result", "result": row} for row in rows])
                self.assertEqual(stream[-1], summary)
                self.assertEqual((summary["event"], summary["exit"]), ("summary", 0))
                if cmd == "verify":
                    def certified(events):
                        return bool(events and events[-1] == summary and
                                    events[0]["result"] == {"phase": "scope", "id": "project",
                                                            "status": "selected"})

                    self.assertTrue(certified(stream))
                    self.assertFalse(certified(stream[:-1]))
                    self.assertEqual([r["phase"] for r in rows], [
                        "scope", "fmt", "types", "lint", "test", "trusted-example",
                        "trusted-example", "trusted-example", "function", "proof"])
                    self.assertIn("selected  scope  selection", invoke("main.gilt"))
                outputs.append((report, invoke()))
            self.assertEqual(outputs[0], outputs[1])

    def test_project_trusted_ref(self):
        project = self.work / "nested"
        project.mkdir()
        run(self.reference(), "init", cwd=project, check=True)

        def git(*args):
            return run("git", "-c", "user.name=Test", "-c", "user.email=test@example.org",
                       "-c", "commit.gpgsign=false", *args, cwd=self.work, check=True).stdout.strip()

        git("init", "-q")
        git("add", "nested")
        git("commit", "-qm", "Reviewed project")
        pin = git("rev-parse", "HEAD")
        tree = git("rev-parse", "HEAD^{tree}")
        git("rm", "--cached", "nested/expected.gilt")
        git("commit", "-qm", "Remove reviewed examples")
        cwd = project / "src"
        args = ("verify", "--trusted-ref", pin)
        outputs = []
        for tool in (self.reference(), self.tool):
            report = json.loads(run(tool, *args, "--json", cwd=cwd, check=True).stdout)
            self.assertEqual(report["results"][0], {
                "phase": "trusted-tree", "id": tree, "status": "selected"})
            outputs.append((report, run(tool, *args, cwd=cwd, check=True).stdout))
        self.assertEqual(*outputs)

        for tool in (self.reference(), self.tool):
            for ref in ("HEAD", "missing-ref"):
                result = run(tool, "verify", "--trusted-ref", ref, "--json", cwd=cwd)
                self.assertEqual(result.returncode, 2, result.stdout)
                self.assertEqual(json.loads(result.stdout)["status"], "invalid")
        for name in ("gilt.json", "contracts.json", "expected.gilt"):
            path = project / name
            saved = path.read_bytes()
            path.write_bytes(saved + b"\n")
            for tool in (self.reference(), self.tool):
                result = run(tool, *args, "--jsonl", cwd=cwd)
                self.assertEqual(result.returncode, 2, result.stdout)
                events = [json.loads(line) for line in result.stdout.splitlines()]
                self.assertEqual(events[-2]["result"]["detail"], f"trusted input changed: {name}")
                self.assertEqual((events[-1]["event"], events[-1]["exit"]), ("summary", 2))
            path.unlink()
            for tool in (self.reference(), self.tool):
                result = run(tool, *args, cwd=cwd)
                self.assertEqual(result.returncode, 2, result.stdout)
                self.assertIn("verify: invalid", result.stdout)
            copy = self.work / name
            copy.write_bytes(saved)
            path.symlink_to(copy)
            for tool in (self.reference(), self.tool):
                result = run(tool, *args, cwd=cwd)
                self.assertEqual(result.returncode, 2, result.stdout)
            path.unlink()
            path.write_bytes(saved)

    def test_driver_reviewed_selection(self):
        driver = self.tool
        run(self.reference(), "init", cwd=self.work, check=True)
        main = self.work / "src/main.gilt"
        other = self.work / "tests/second.gilt"
        original = main.read_text()
        other.write_text(original)
        for name in ("contracts.json", "gilt.json"):
            path = self.work / name
            data = json.loads(path.read_text())
            if name == "gilt.json":
                data["lint"] = {"denyImplementationComments": True}
            mapping = data if name == "contracts.json" else data["verify"]["examples"]
            mapping["tests/second.gilt"] = mapping["src/main.gilt"]
            path.write_text(json.dumps(data))

        def git(*args):
            return run("git", *args, cwd=self.work, check=True).stdout.strip()

        git("init", "-q")
        git("add", ".")
        tree = git("write-tree")
        args = ("verify", "--trusted-ref", tree, "--jsonl")
        tools = self.work / "bin"
        tools.mkdir()
        (tools / "git").symlink_to(shutil.which("git"))
        (tools / "z3").symlink_to(shutil.which(os.environ.get("GILT_Z3", "z3")))

        def verify(tool, selection, status):
            result = run(tool, *args, *selection, cwd=self.work,
                         env={"PATH": str(tools)} if tool == driver else None)
            self.assertEqual(result.returncode, status, result)
            events = [json.loads(line) for line in result.stdout.splitlines()]
            self.assertEqual((events[-1]["event"], events[-1]["exit"]), ("summary", status))
            return events

        for selection, scope, files in [
                ((), "project", ["src/main.gilt", "tests/second.gilt"]),
                (("src/main.gilt",), "selection", ["src/main.gilt"])]:
            expected = verify(self.reference(), selection, 0)
            rows = [e["result"] for e in expected[:-1]]
            self.assertEqual([r["id"] for r in rows[:2]], [tree, scope])
            self.assertEqual([r["id"] for r in rows if r["phase"] == "proof"], files)
            self.assertEqual(verify(driver, selection, 0), expected)
            for name, before, after in [
                    ("gilt.json", '"denyWarnings": true', '"denyWarnings": false'),
                    ("contracts.json", "(x == 7)", "(x == 9)"),
                    ("expected.gilt", "matches_byte(7)", "matches_byte(9)")]:
                path = self.work / name
                saved = path.read_text()
                self.assertIn(before, saved)
                path.write_text(saved.replace(before, after))
                if name != "gilt.json":
                    main.write_text(original.replace("7", "9"))
                events = verify(driver, selection, 2)
                self.assertEqual(events[-2]["result"]["detail"], f"trusted input changed: {name}")
                path.write_text(saved)
                main.write_text(original)
            for source, gate in [(original.rstrip(), "fmt"), ("// Note\n" + original, "lint")]:
                main.write_text(source)
                for tool in (self.reference(), driver):
                    events = verify(tool, selection, 1)
                    self.assertEqual(events[-1], dict(expected[-1], exit=1, status="failed"))
                    rows = [e["result"] for e in events[:-1]]
                    self.assertEqual([r["id"] for r in rows if r["phase"] == "proof"], files)
                    self.assertIn({"phase": gate, "id": "src/main.gilt", "status": "failed"}, rows)
                    if gate == "lint":
                        self.assertIn("implementation-comment",
                                      [r.get("diagnostic", {}).get("code") for r in rows])
            main.write_text(original.replace("{\n    (x == 7)", "{\n    ((x == 7) || (x == 255))"))
            rows = [e["result"] for e in verify(driver, selection, 1)[:-1]]
            self.assertEqual([r["phase"] for r in rows if r["status"] == "failed"],
                             ["function", "proof"])
            self.assertIn({"x": "255"}, [r.get("diagnostic", {}).get("counterexample") for r in rows])
            main.write_text(original)
            self.assertEqual(verify(driver, selection, 0), expected)
        (tools / "z3").unlink()
        events = verify(driver, (), 3)
        self.assertIn("missing Z3", json.dumps(events))

    def test_project_without_git(self):
        run(self.reference(), "init", cwd=self.work, check=True)
        tools = self.work / "bin"
        tools.mkdir()
        for tool in "dirname mktemp mkdir rm cp realpath sort timeout mv cat cmp".split():
            (tools / tool).symlink_to(shutil.which(tool))
        env = {"PATH": str(tools), "TMPDIR": str(self.work),
               "GILT_Z3": shutil.which(os.environ.get("GILT_Z3", "z3"))}
        for cmd in ("check", "test", "verify"):
            run(self.tool, cmd, cwd=self.work, env=env, check=True)
        for tool in (self.reference(), self.tool):
            result = run(tool, "verify", "--trusted-ref", "HEAD", "--json", cwd=self.work, env=env)
            self.assertEqual(result.returncode, 3, result.stdout)
            report = json.loads(result.stdout)
            self.assertEqual(report["status"], "incomplete")
            if tool == self.tool:
                self.assertIn("verify --trusted-ref: missing git", report["results"][-1]["detail"])

    def test_project_verify_lint(self):
        source = self.work / "one.gilt"
        source.write_text("fn same(x: u8) -> u8\n{\n    x\n}\n")
        snapshot = {"schema_version": 1, "semantics": "proof-pure-unsigned-v2", "functions": {
            "same": {"parameters": [["x", "u8"]], "returns": "u8", "requires": [], "ensures": []}}}
        (self.work / "review.json").write_text(json.dumps({source.name: snapshot}))
        for deny in (True, False):
            manifest = {"edition": 1, "sources": [source.name], "verify": {
                "contracts": "review.json", "proof": "required", "denyWarnings": deny}}
            (self.work / "gilt.json").write_text(json.dumps(manifest))
            for tool in (self.reference(), self.tool):
                result = run(tool, "verify", "--json", cwd=self.work)
                self.assertEqual(result.returncode, int(deny), result.stdout)
                rows = json.loads(result.stdout)["results"]
                self.assertEqual(rows[3]["status"], "error" if deny else "warning")
                self.assertEqual(rows[3]["diagnostic"]["code"], "missing-postcondition")
                self.assertEqual(rows[4]["status"], "failed" if deny else "passed")
                self.assertEqual(rows[-1]["status"], "passed")

    def test_project_verify_comments(self):
        run(self.reference(), "init", cwd=self.work, check=True)
        source = self.work / "src/main.gilt"
        original = source.read_text()
        manifest = self.work / "gilt.json"
        config = json.loads(manifest.read_text())
        for policy, text, code in [
                ("denyImplementationComments", "//! Module\n\n/// Check seven.\n", None),
                ("denyImplementationComments", "/// " + "x"*65537 + "\n", None),
                ("denyImplementationComments", "// Note\n", "implementation-comment"),
                ("denyComments", "/// Check seven.\n", "comment-forbidden")]:
            manifest.write_text(json.dumps(config | {"lint": {policy: True}}))
            source.write_text(text + original)
            for tool in (self.reference(), self.tool):
                result = run(tool, "verify", "--json", cwd=self.work)
                self.assertEqual(result.returncode, int(bool(code)), result.stdout)
                if code:
                    self.assertIn(code, result.stdout)

    def test_reviewed_input_locations(self):
        run(self.reference(), "init", cwd=self.work, check=True)
        main = self.work / "src/main.gilt"
        trusted = self.work / "expected.gilt"
        for path, code, before, after in [
                (main, "contract-changed", "(x == 7));", "(7 == x));"),
                (trusted, "type", "matches_byte", "missing")]:
            with self.subTest(path=path):
                original = path.read_text()
                text = original.replace(before, after, 1)
                path.write_text(text)
                failed = run(self.tool, "verify", "--json", cwd=self.work)
                path.write_text(original)
                self.assertEqual(failed.returncode, 1, failed)
                row = next(r for r in json.loads(failed.stdout)["results"]
                           if r.get("diagnostic", {}).get("code") == code)
                self.assertEqual(row["id"], str(path.relative_to(self.work)))
                problem = row["diagnostic"]
                expression = text[problem["start"]:problem["end"]]
                self.assertIn(after.split(")")[0], expression)
                self.assertEqual(problem["expression"], expression)

    def test_project_verify_gates(self):
        run(self.reference(), "init", cwd=self.work, check=True)
        protected = {p: p.read_bytes() for p in self.work.iterdir() if p.is_file()}
        source = self.work / "src/main.gilt"
        original = source.read_text()
        for tool in (self.reference(), self.tool):
            source.write_text(original)
            for args in [("--exact", "src/main.gilt::seven"), ("--filter", "seven"),
                         ("--failed",), ("--list",), ("expected.gilt",)]:
                rejected = run(tool, "verify", *args, "--json", cwd=self.work)
                self.assertEqual(rejected.returncode, 2, rejected.stdout)
                self.assertEqual([r["phase"] for r in json.loads(rejected.stdout)["results"]], ["command"])
            for edit, gate in [(original.rstrip(), "fmt"),
                               (original.replace("matches_byte(7)", "matches_byte(8)"), "test"),
                               (original.replace("(x == 7));", "(7 == x));"), "proof"),
                               (original.replace("{\n    (x == 7)", "{\n    (x >= 7)"), "trusted-example")]:
                source.write_text(edit)
                result = run(tool, "verify", "--jsonl", cwd=self.work)
                self.assertEqual(result.returncode, 1, result.stdout)
                events = [json.loads(line) for line in result.stdout.splitlines()]
                self.assertEqual((events[-1]["event"], events[-1]["exit"]), ("summary", 1))
                rows = [e["result"] for e in events[:-1]]
                failed = {r["phase"] for r in rows if r["status"] == "failed"}
                if gate == "trusted-example":
                    self.assertEqual(failed, {"trusted-example", "function", "proof"})
                    witness = next(r["diagnostic"] for r in rows
                                   if r.get("diagnostic", {}).get("code") == "postcondition")
                    self.assertGreater(int(witness["counterexample"]["x"]), 7)
                    self.assertIsInstance(witness["counterexample"]["x"], str)
                else:
                    self.assertEqual(failed, {gate})
                if gate == "proof":
                    self.assertIn("contract-changed", result.stdout)
                self.assertEqual(source.read_text(), edit)
            for path, data in protected.items():
                self.assertEqual(path.read_bytes(), data)

    def test_project_model_unknown_preserves_the_obligation(self):
        run(self.tool, "init", cwd=self.work, check=True)
        solver = self.work / "solver"
        solver.write_text("""#!/bin/sh
if [ "$1" = -version ]; then echo 'Z3 version fixture'
elif grep -q get-value; then printf 'sat\\nunknown\\n'
else printf 'sat\\nsat\\n'; fi
""")
        solver.chmod(0o700)
        result = run(self.tool, "verify", "--jsonl", env=dict(os.environ, GILT_Z3=str(solver)), cwd=self.work)
        self.assertEqual(result.returncode, 3, result)
        events = [json.loads(line) for line in result.stdout.splitlines()]
        self.assertEqual(events[-1]["exit"], 3)
        issue, = [e["result"]["diagnostic"] for e in events if e["event"] == "diagnostic"]
        self.assertEqual(issue["code"], "proof-inconclusive")
        self.assertIn("solver returned unknown", issue["message"])
        self.assertIn("matches_byte", issue["message"])
        self.assertTrue(issue["expression"])
        self.assertIsNone(issue["counterexample"])

    def test_model_error_after_unknown_keeps_the_solver_answer(self):
        run(self.tool, "init", cwd=self.work, check=True)
        self.source.write_text("fn keep(x:u8)->u8 ensures result==x; {0}")
        solver = self.work / "solver"
        solver.write_text("""#!/bin/sh
if [ "$1" = -version ]; then echo 'Z3 version fixture'
elif grep -q get-value; then
    printf 'sat\\n%s\\n(error "line 12 column 15: model is not available")\\n' "$ANSWER"
    exit "$STATUS"
else printf 'sat\\nsat\\n'; fi
""")
        solver.chmod(0o700)
        for args, code in [(("verify",), 3), (("prove", self.source), 2)]:
            for answer, status, reason in [("unknown", 1, "solver returned unknown"),
                                           ("sat", 1, "solver failed"), ("unknown", 124, "solver timeout")]:
                with self.subTest(args=args, answer=answer, status=status):
                    env = dict(os.environ, GILT_Z3=str(solver), ANSWER=answer, STATUS=str(status))
                    result = run(self.tool, *args, "--json", env=env, cwd=self.work)
                    self.assertEqual(result.returncode, code, result)
                    report = json.loads(result.stdout)
                    issue, = ([r["diagnostic"] for r in report["results"] if "diagnostic" in r]
                              if code == 3 else report["diagnostics"])
                    self.assertEqual(issue["code"], "proof-inconclusive")
                    self.assertIn(reason, issue["message"])
                    self.assertTrue(issue["expression"])
                    self.assertIsNone(issue.get("counterexample"))

    def test_project_verify_incomplete(self):
        run(self.reference(), "init", cwd=self.work, check=True)
        solver = self.work / "solver"
        for answer, reason in (("unknown", "solver returned unknown"), ("", "unexpected"),
                               ("unexpected", "unexpected"), ("unsat\\nunsat", "unexpected"),
                               (124, "solver timeout"), (1, "solver failed")):
            response = f"exit {answer}" if isinstance(answer, int) else f"printf 'sat\\n{answer}\\n'"
            solver.write_text("#!/bin/sh\nif [ \"$1\" = -version ]; then echo 'Z3 version fixture'; "
                              f"else cat >/dev/null; {response}; fi\n")
            solver.chmod(0o700)
            for tool in (self.reference(), self.tool) if answer == "unknown" else (self.tool,):
                result = run(tool, "verify", "--json", env=dict(os.environ, GILT_Z3=str(solver)),
                             cwd=self.work)
                self.assertEqual(result.returncode, 3, result.stdout)
                report = json.loads(result.stdout)
                self.assertEqual(report["status"], "incomplete")
                self.assertEqual(report["results"][-1]["status"], "unknown")
                if answer == "unknown":
                    self.assertIn("proof-inconclusive", result.stdout)
                if tool == self.tool:
                    self.assertIn(reason, result.stdout)
                    if answer == "unknown":
                        issue = next(r["diagnostic"] for r in report["results"]
                                     if r.get("diagnostic", {}).get("code") == "proof-inconclusive")
                        self.assertIn("matches_byte", issue["message"])
                        self.assertGreater(issue["end"], issue["start"])
                        source = (self.work / "src/main.gilt").read_bytes()
                        self.assertEqual(issue["expression"], source[issue["start"]:issue["end"]].decode())
                    built = run(tool, "build", "--source", "src/main.gilt", "--out", self.out,
                                "--json", cwd=self.work, env=dict(os.environ, GILT_Z3=str(solver)))
                    self.assertEqual(built.returncode, 3, built)
                    self.assertIn(reason, built.stdout)
                    self.assertFalse(self.out.exists())

    @unittest.skipUnless(platform.system() == "Linux" and platform.machine() == "x86_64",
                         "requires Linux x86-64")
    def test_project_requires_complete_examples(self):
        run(self.reference(), "init", cwd=self.work, check=True)
        main = self.work / "src/main.gilt"
        main.write_text(main.read_text() + "\ntest one {\n    true\n}\n\ntest two {\n    true\n}\n")
        run(self.tool, "verify", cwd=self.work, check=True)
        tool = shutil.copytree(self.tool.parent, self.work / "stage") / "gilt-driver"
        samples = tool.with_name("samples")
        samples.rename(tool.with_name("runner"))
        for prefix, example in [("", "one"), ("::trusted", "lower_neighbor")]:
            record = f"success\nsrc/main.gilt{prefix}::{example}\n"
            malformed = record.replace("success", "failure") + "1 2 0 1 1\n"
            for name in (["upper_neighbor", "exact"] if prefix else ["two"]):
                malformed += f"success\nsrc/main.gilt{prefix}::{name}\n"
            for output in ["", record, record * 3, record.rstrip(), "filtered\nwrong\n", malformed]:
                with self.subTest(prefix=prefix, output=output):
                    samples.write_text('#!/bin/sh\ncase "$(cat "$4")" in\n'
                                       f"src/main.gilt{prefix}) printf '%s' '{output}' ;;\n"
                                       '*) exec "$(dirname "$0")/runner" "$@" ;;\nesac\n')
                    samples.chmod(0o755)
                    result = run(tool, "build", "--source", "src/main.gilt", "--out", self.out,
                                 "--backend", "direct", "--json", cwd=self.work)
                    self.assertEqual(result.returncode, 3, result)
                    self.assertFalse(self.out.exists())
        samples.write_text('#!/bin/sh\n"$(dirname "$0")/runner" "$@" | sed "s/^success$/succ\\\\x00ess/"\n')
        self.assertEqual(run(tool, "verify", cwd=self.work).returncode, 3)
        samples.write_text("#!/bin/sh\nexit 0\n")
        self.assertEqual(run(tool, "test", cwd=self.work).returncode, 3)

    def test_retry_rejects_concurrent_state_creation(self):
        run(self.reference(), "init", cwd=self.work, check=True)
        tool = shutil.copytree(self.tool.parent, self.work / "stage") / "gilt-driver"
        state = self.work / ".gilt/failed.json"
        state.parent.mkdir(exist_ok=True)
        samples = tool.with_name("samples")
        samples.rename(tool.with_name("runner"))
        samples.write_text('#!/bin/sh\necho \'["other::failed"]\' > .gilt/failed.json\n'
                           'exec "$(dirname "$0")/runner" "$@"\n')
        samples.chmod(0o755)
        state.unlink(missing_ok=True)
        result = run(tool, "test", cwd=self.work)
        self.assertEqual(state.read_text(), '["other::failed"]\n')
        self.assertEqual(result.returncode, 3)

    def test_runtime_c_identity_includes_compactor(self):
        tool = shutil.copytree(self.tool.parent, self.work / "stage") / "gilt-driver"
        self.source.write_text("program { print(7); }")
        hashes = []
        for i in range(2):
            out = self.work / f"out{i}"
            run(tool, "runtime", self.source, "--out", out, check=True)
            hashes.append(json.loads((out / "build.json").read_text())["compiler_sha256"])
            with tool.with_name("project").open("ab") as stream:
                stream.write(b"\0")
        self.assertNotEqual(*hashes)

    def test_project_build(self):
        self.check_project_build(self.tool, self.reference())

    def test_driver_project_build(self):
        driver = self.tool
        self.check_project_build(driver, driver)

    @unittest.skipUnless(platform.system() == "Linux" and platform.machine() == "x86_64",
                         "requires Linux x86-64")
    def test_driver_project_translation(self):
        driver = self.tool
        checker = os.environ.get("GILT_TRANSLATION_CHECKER") or str(self.reference())
        entry, _ = self.init_answer_project(driver)
        built = run(driver, "build", "--source", "src/answer.gilt", "--backend", "direct",
                    "--require-translation-validation", "--out", self.out, "--json",
                    env=dict(self.direct_env(), GILT_TRANSLATION_CHECKER=checker),
                    cwd=entry.parent, check=True)
        report = json.loads(built.stdout)
        self.assertEqual(report["verification"]["exit"], 0)
        self.assertEqual(report["source_sha256"], hashlib.sha256(entry.read_bytes()).hexdigest())
        self.assertEqual(report["translation_validation"], "passed")

    def commit_reviewed_project(self):
        run("git", "init", "-q", cwd=self.work, check=True)
        run("git", "add", ".", cwd=self.work, check=True)
        run("git", "-c", "user.name=Test", "-c", "user.email=test@example.org",
            "-c", "commit.gpgsign=false", "commit", "-qm", "Reviewed project",
            cwd=self.work, check=True)
        return run("git", "rev-parse", "HEAD^{tree}", cwd=self.work, check=True).stdout.strip()

    def test_driver_project_build_trusted_ref(self):
        driver = self.tool
        run(driver, "init", cwd=self.work, check=True)
        tree = self.commit_reviewed_project()
        args = (driver, "build", "--trusted-ref", "HEAD", "--out", self.out,
                "--json", "--backend", "direct", "--source", "src/main.gilt")
        for name in ("gilt.json", "contracts.json", "expected.gilt"):
            path = self.work / name
            reviewed = path.read_bytes()
            path.write_bytes(reviewed + b"\n")
            failed = run(*args, cwd=self.work)
            self.assertEqual(failed.returncode, 2, failed)
            self.assertIn(f"trusted input changed: {name}", failed.stdout)
            self.assertFalse(self.out.exists())
            path.write_bytes(reviewed)
        result = run(*args, cwd=self.work, check=True)
        verification = json.loads(result.stdout)["verification"]
        self.assertIn({"phase": "trusted-tree", "id": tree, "status": "selected"},
                      verification["results"])
        self.assertEqual(verification["rerun"], ["gilt", "verify", "--trusted-ref", "HEAD", "--json"])
        self.assertEqual(run(self.out / "program", input="0 7\n", check=True).stdout, "1\n")

    def init_answer_project(self, verifier):
        run(verifier, "init", cwd=self.work, check=True)
        entry = self.work / "src/answer.gilt"
        entry.write_text("fn answer(x: u8) -> u8\n    ensures (result == x);\n{\n    x\n}\n")
        manifest = self.work / "gilt.json"
        policy = json.loads(manifest.read_text())
        policy["verify"]["examples"]["src/answer.gilt"] = "answer.gilt"
        (self.work / "answer.gilt").write_text("test identity { answer(42) == 42 }\n")
        manifest.write_text(json.dumps(policy))
        contracts = self.work / "contracts.json"
        reviewed = json.loads(contracts.read_text())
        reviewed["src/answer.gilt"] = dict(reviewed["src/main.gilt"], functions={
            "answer": {"parameters": [["x", "u8"]], "returns": "u8",
                       "requires": [], "ensures": ["(result == x)"]}})
        contracts.write_text(json.dumps(reviewed))
        return entry, contracts

    def check_project_build(self, tool, verifier):
        entry, contracts = self.init_answer_project(verifier)
        sibling = self.work / "src/main.gilt"
        protected = contracts.read_bytes()
        args = (tool, "build", "--source", "src/answer.gilt", "--backend", "direct",
                "--json", "--out")
        run(verifier, "verify", cwd=self.work, check=True)
        result = run(*args, self.out, cwd=entry.parent, check=True)
        report = json.loads(result.stdout)
        self.assertEqual(report, json.loads((self.out / "build.json").read_text()))
        verification = report["verification"]
        self.assertEqual((verification["command"], verification["exit"]), ("verify", 0))
        self.assertIn({"phase": "source", "id": "src/answer.gilt", "status": "selected"},
                      verification["results"])
        self.assertIn({"phase": "scope", "id": "project", "status": "selected"},
                      verification["results"])
        self.assertEqual(report["source_sha256"], hashlib.sha256(entry.read_bytes()).hexdigest())
        self.assertEqual(report["baseline_sha256"], hashlib.sha256(protected).hexdigest())
        self.assertEqual({row["path"]: row["sha256"] for row in report["project_inputs"]}, {
            name: hashlib.sha256((self.work / name).read_bytes()).hexdigest()
            for name in ("gilt.json", "contracts.json", "src/main.gilt", "src/answer.gilt",
                         "expected.gilt", "answer.gilt")})
        program = self.out / "program"
        self.assertEqual(run(program, input="0 42\n", check=True).stdout, "42\n")
        previous = program.read_bytes()
        previous_report = (self.out / "build.json").read_bytes()
        sibling.write_text(sibling.read_text().replace("{\n    (x == 7)", "{\n    (x >= 7)"))
        self.assertEqual(run(verifier, "verify", cwd=self.work).returncode, 1)
        fresh = self.work / "fresh"
        failed = run(*args, fresh, cwd=self.work)
        self.assertEqual(failed.returncode, 1, failed.stderr)
        rows = json.loads(failed.stdout)["results"]
        self.assertIn({"phase": "proof", "id": "src/main.gilt", "status": "failed"}, rows)
        self.assertFalse(fresh.exists())
        self.assertNotEqual(run(*args, self.out, cwd=self.work).returncode, 0)
        self.assertEqual(program.read_bytes(), previous)
        self.assertEqual((self.out / "build.json").read_bytes(), previous_report)
        self.assertEqual(contracts.read_bytes(), protected)

    def test_project_build_selection(self):
        self.check_project_build_selection(self.tool, self.reference())

    def test_project_replay_requires_a_reviewed_contract(self):
        tool = self.tool
        run(tool, "init", cwd=self.work, check=True)
        (self.work / "contracts.json").write_text("{}")
        result = run(tool, "build", "--source", "src/main.gilt", "--out", self.out,
                     "--require-replay", "proof.json", cwd=self.work)
        self.assertEqual(result.returncode, 1, result)
        self.assertIn("failed  missing-contract  src/main.gilt", result.stdout)
        self.assertFalse(self.out.exists())

    def test_driver_project_build_selection(self):
        driver = self.tool
        self.check_project_build_selection(driver, driver)

    def check_project_build_selection(self, tool, verifier):
        run(verifier, "init", cwd=self.work, check=True)
        main = "src/main.gilt"
        self.source.write_bytes((self.work / main).read_bytes())
        for args in [(), ("--source", "src"), ("--source", self.source.name),
                     ("--source", "../src/main.gilt"), ("--source", "./src/main.gilt"),
                     ("--source", main, "--source", main),
                     ("--source", main, "--baseline", "contracts.json"),
                     ("--source", main, "--trusted-ref", "missing"),
                     (main, "--source", main)]:
            with self.subTest(args=args):
                result = run(tool, "build", *args, "--out", self.out, cwd=self.work)
                self.assertEqual(result.returncode, 2, result.stdout)
                self.assertFalse(self.out.exists())
        result = run(tool, "build", "--source", main, "--out", self.out, "--json",
                     cwd=self.work, env=dict(os.environ, GILT_Z3="missing-z3"))
        self.assertEqual(result.returncode, 3, result.stderr)
        self.assertEqual(json.loads(result.stdout)["status"], "incomplete")
        self.assertFalse(self.out.exists())

    def test_project_verify_map(self):
        run(self.reference(), "init", cwd=self.work, check=True)
        source = self.work / "tests/added.gilt"
        source.write_text("test more {\n    true\n}\n")
        for tool in (self.reference(), self.tool):
            full = run(tool, "verify", "--json", cwd=self.work)
            self.assertEqual(full.returncode, 1, full.stdout)
            rows = json.loads(full.stdout)["results"]
            self.assertEqual([(r["phase"], r["status"]) for r in rows[-3:]],
                             [("missing-trusted-examples", "failed"), ("missing-contract", "failed"),
                              ("proof", "blocked")])
            partial = run(tool, "verify", "src", "--json", cwd=self.work, check=True)
            self.assertEqual(json.loads(partial.stdout)["results"][0]["id"], "selection")
        (self.work / "src/main.gilt").unlink()
        for tool in (self.reference(), self.tool):
            missing = run(tool, "verify", "--json", cwd=self.work)
            self.assertEqual(missing.returncode, 1, missing.stdout)
            self.assertIn("missing-source", missing.stdout)

    def test_project_check(self):
        nested = self.project_fixture()
        for tool in (self.tool, self.reference()):
            result = run(tool, "check", "--json", cwd=nested)
            self.assertEqual(result.returncode, 1, result.stderr)
            report = json.loads(result.stdout)
            self.assertEqual(report["status"], "failed")
            helper, error, caller = report["results"]
            self.assertEqual(helper, {"phase": "types", "id": "src/helper.gilt", "status": "passed"})
            self.assertEqual(caller, {"phase": "types", "id": "src/sub/main.gilt", "status": "failed"})
            self.assertEqual(error["diagnostic"], {
                "code": "name", "message": "unknown function `missing`",
                "start": 17, "end": 27, "counterexample": None})
            self.assertEqual((error["id"], error["line"], error["column"]), (caller["id"], 1, 18))
            events = [json.loads(row) for row in run(tool, "check", ".", "--jsonl", cwd=nested).stdout.splitlines()]
            self.assertEqual([row["event"] for row in events], ["diagnostic", "result", "summary"])
            self.assertEqual(events[0]["result"], error)
            self.assertEqual(events[1]["result"], caller)
            self.assertEqual(events[-1], {"event": "summary", "command": "check", "exit": 1,
                                           "rerun": ["gilt", "check", ".", "--jsonl"],
                                           "schema_version": 2, "status": "failed"})
        (nested / "main.gilt").write_text("fn missing(x:u8)->u8 { x } test wrong { false }")
        for tool in (self.tool, self.reference()):
            passed = run(tool, "check", cwd=nested, check=True)
            self.assertEqual(passed.stdout, "passed  types  src/helper.gilt\n"
                             "passed  types  src/sub/main.gilt\ncheck: passed\n")
            selected = run(tool, "check", "main.gilt", "--edition", "1", "--json", cwd=nested, check=True)
            self.assertEqual(json.loads(selected.stdout)["results"],
                             [{"phase": "types", "id": "src/sub/main.gilt", "status": "passed"}])
        legacy = run(self.tool, "check", "main.gilt", "--json", cwd=nested)
        self.assertEqual(legacy.returncode, 0, legacy.stderr)
        self.assertEqual(json.loads(legacy.stdout)["tests_passed"], 0)

    def test_project_boundaries(self):
        nested = self.project_fixture()
        boundary = nested.parent / ".git"
        boundary.touch()
        for tool in (self.tool, self.reference()):
            for args, code in [((), 2), (("--edition", "2"), 2), (("--filter", "x"), 2),
                               (("--jsonl",), 2), (("missing", "--edition", "1"), 3)]:
                result = run(tool, "check", *args, "--json", cwd=nested)
                self.assertEqual(result.returncode, code)
                report = json.loads(result.stdout)
                self.assertEqual(report["status"], "invalid" if code == 2 else "incomplete")
                self.assertEqual(report["results"][0]["phase"], "command")
        manifest = nested.parent / "gilt.json"
        config = {"edition": 1, "sources": ["helper.gilt"],
                  "verify": {"contracts": "review.json", "proof": "required"}}
        manifest.write_text(json.dumps(config))
        for tool in (self.tool, self.reference()):
            result = run(tool, "check", cwd=nested, check=True)
            self.assertEqual(result.stdout, "passed  types  helper.gilt\ncheck: passed\n")
            self.assertEqual(run(tool, "check", ".", cwd=nested).returncode, 2)
        (nested.parent / "link").symlink_to(nested)
        for change in [{"sources": ["../input.gilt"]}, {"sources": ["link"]},
                       {"sources": []}, {"sources": ["missing"]}, {"edition": 2},
                       {"unexpected": True}, {"verify": {"proof": "required"}}]:
            manifest.write_text(json.dumps(config | change))
            for tool in (self.tool, self.reference()):
                self.assertEqual(run(tool, "check", cwd=nested).returncode, 2, change)

    def test_project_integer_conversion_hint(self):
        for actual, expected, bounds in [
                ("u16", "u8", "0..=255"),
                ("u8", "u16", "0..=65535"),
                ("i8", "u32", "0..=4294967295"),
                ("u8", "i64", "-9223372036854775808..=9223372036854775807"),
                ("u8", "u64", "0..=18446744073709551615")]:
            source = f"fn f(x:{actual})->{expected} {{x}}"
            self.check_project_conversion(source, "x", actual, expected, bounds)

    def test_project_mixed_width_operands(self):
        for expected, actual, bounds, body, operand in [
                ("u8", "u16", "0..=255", "x==y", "y"),
                ("i16", "u8", "-32768..=32767", "x < y + 1", "y + 1"),
                ("u32", "i8", "0..=4294967295", "x + y == 0", "y"),
                ("u64", "u8", "0..=18446744073709551615", "if true {x} else {y} == 0", "y")]:
            source = f"fn f(x:{expected},y:{actual})->bool {{{body}}}"
            self.check_project_conversion(source, operand, actual, expected, bounds)

    def test_project_nested_conversion_context(self):
        for source, operand in [
                ("fn f(x:u8,y:i32)->i32 {if true {x} else {y}}", "x"),
                ("fn f(x:u8)->i32 {if true {x} else {0}}", "x"),
                ("fn f(x:Option<u8>)->i32 {match x {Some(v)=>v, None=>0}}", "v"),
                ("fn g(y:i32)->bool {true} fn f(x:u8)->bool {g(x + 1)}", "x + 1"),
                ("fn f(x:u8,y:i32)->bool {y != (x + 1)}", "(x + 1)")]:
            self.check_project_conversion(source, operand, "u8", "i32", "-2147483648..=2147483647")

    def test_project_constructor_conversion_context(self):
        for result, constructor in [("Option<u8>", "Some"), ("Result<u8,bool>", "Ok"),
                                    ("Result<bool,u8>", "Err")]:
            source = f"fn f(x:u16,y:u32)->{result} {{{constructor}(if true {{x + 1}} else {{y}})}}"
            self.check_project_conversion(source, "x + 1", "u16", "u8", "0..=255")
        for body in ["Some(if true {x + 1} else {y + x})",
                     "if true {Some(if true {x + 1} else {0})} else {Some(y)}",
                     "Some(if true {if true {x + 1} else {y}} else {0})"]:
            source = f"fn f(x:u16,y:u32)->Option<u8> {{{body}}}"
            self.check_project_conversion(source, "x + 1", "u16", "u8", "0..=255")
        source = "fn f(x:u16,y:u32)->Option<u8> {Some(1 + (if true {x} else {y}))}"
        self.check_project_conversion(source, "y", "u32", "u16", "0..=65535")
        source = "fn f(s:string,x:u16,y:u32)->string {s.slice(if true {x + 1} else {y},1)}"
        self.check_project_conversion(source, "x + 1", "u16", "u64", "0..=18446744073709551615")

    def check_project_conversion(self, source, operand, actual, expected, bounds):
        with self.subTest(source=source):
            self.source.write_text(source)
            start = source.rindex(operand)
            for tool in (self.reference(), self.tool):
                with self.subTest(tool=tool):
                    result = run(tool, "check", self.source, "--edition", "1", "--json", cwd=self.work)
                    self.assertEqual(result.returncode, 1, result)
                    error, types = json.loads(result.stdout)["results"]
                    self.assertEqual(error["diagnostic"], {
                        "code": "type", "start": start, "end": start + len(operand),
                        "counterexample": None,
                        "message": f"expected `{expected}`, found `{actual}`; use "
                                   f"`convert<{expected}>(value)` for values in {bounds}"})
                    self.assertEqual(types["status"], "failed")

    def check_invalid_utf8(self, result, start, end, line, column):
        events = [json.loads(line) for line in result.stdout.splitlines()]
        summary = events[-1]
        self.assertEqual((result.returncode, summary["exit"], summary["status"]), (1, 1, "failed"))
        rows = summary["results"] if "results" in summary else [e["result"] for e in events[:-1]]
        error, = [row for row in rows if row["phase"] == "diagnostic"]
        self.assertEqual((error["line"], error["column"]), (line, column))
        self.assertEqual(error["diagnostic"], {"code": "syntax", "message": "invalid UTF-8 in source",
                                               "start": start, "end": end, "counterexample": None})
        self.assertFalse(any(row["phase"] == "types" and row["id"] == error["id"] for row in rows))

    @unittest.skipIf(os.geteuid() == 0, "root can read files without permission")
    def test_project_io_failure(self):
        nested = self.project_fixture()
        (nested / "main.gilt").chmod(0)
        for tool in (self.tool, self.reference()):
            result = run(tool, "check", "--jsonl", cwd=nested)
            self.assertEqual(result.returncode, 3)
            self.assertEqual(json.loads(result.stdout.splitlines()[-1])["status"], "incomplete")

    def test_project_invalid_utf8(self):
        nested = self.project_fixture()
        for tool in (self.tool, self.reference()):
            for suffix, width in [(b"\xff\nfn id(x:u8)->u8 {x}", 1), (b"\xe2\x82Z", 2),
                                  (b"\xf0\x90\x80", 3), (b"\xed\xa0\x80", 1)]:
                (nested / "main.gilt").write_bytes(b"// \xc3\xa9\n// " + suffix)
                result = run(tool, "check", "--jsonl", cwd=nested)
                self.check_invalid_utf8(result, 9, 9 + width, 2, 4)
            (nested / "main.gilt").write_bytes(b"// \xc3\xa9\xe2\x82")
            human = run(tool, "check", ".", cwd=nested)
            self.assertEqual((human.returncode, human.stdout, human.stderr), (1,
                "error[syntax]: invalid UTF-8 in source\n --> src/sub/main.gilt:1:5\n"
                "1 | // é\n  |     ^\ncheck: failed\n", ""))

    def test_project_verify_invalid_utf8(self):
        run(self.reference(), "init", cwd=self.work, check=True)
        (self.work / "src/main.gilt").write_bytes(b"// \xc3\xa9\xff")
        for tool in (self.tool, self.reference()):
            result = run(tool, "verify", "src", "--json", cwd=self.work)
            self.check_invalid_utf8(result, 5, 6, 1, 5)
            self.assertEqual([row["phase"] for row in json.loads(result.stdout)["results"]],
                             ["scope", "diagnostic"])

    def test_project_invalid_trusted_utf8(self):
        run(self.reference(), "init", cwd=self.work, check=True)
        (self.work / "expected.gilt").write_bytes(b"// \xc3\xa9\n// \xe2\x82Z")
        tree = self.commit_reviewed_project()
        for args in [("--json",), ("--trusted-ref", tree, "--jsonl"), ()]:
            expected = run(self.reference(), "verify", *args, cwd=self.work)
            self.assertEqual(expected.returncode, 2, expected)
            result = run(self.tool, "verify", *args, cwd=self.work)
            self.assertEqual(result.returncode, 2, result)
            if args:
                self.assertEqual([json.loads(line) for line in result.stdout.splitlines()],
                                 [json.loads(line) for line in expected.stdout.splitlines()])
            else:
                self.assertEqual(result.stdout, expected.stdout)
        result = run(self.tool, "test", "--json", cwd=self.work)
        self.check_invalid_utf8(result, 9, 11, 2, 4)
        self.assertEqual(json.loads(result.stdout)["results"][-2]["id"], "expected.gilt")

    def test_project_from_init(self):
        reference = self.reference()
        run(reference, "init", cwd=self.work, check=True)
        protected = {p: p.read_bytes() for p in self.work.iterdir() if p.is_file()}
        nested = self.work / "src"
        for tool in (self.tool, reference):
            report = json.loads(run(tool, "check", "--json", cwd=nested, check=True).stdout)
            self.assertEqual(report["results"], [{"id": "src/main.gilt", "phase": "types", "status": "passed"}])
            for args in [("--filter", "x"), ("--edition", "2"), ("--json",), ("--jsonl",)]:
                rejected = run(tool, "check", *args, "--json", cwd=nested)
                self.assertEqual(rejected.returncode, 2)
                self.assertEqual([row["phase"] for row in json.loads(rejected.stdout)["results"]], ["command"])
        for path, data in protected.items():
            self.assertEqual(path.read_bytes(), data)

    def test_project_check_without_functions(self):
        for text in ("", "test wrong { false }"):
            self.source.write_text(text)
            for tool in (self.tool, self.reference()):
                result = run(tool, "check", "--edition", "1", self.source, check=True)
                self.assertEqual(result.stdout, "passed  types  input.gilt\ncheck: passed\n")

    def test_project_file_selection(self):
        nested = self.project_fixture()
        other = self.work / 'unlisted "ä".gilt'
        other.write_text("fn a(x:u8)->u8 { true }")
        for tool in (self.tool, self.reference()):
            result = run(tool, "check", "--json", other, cwd=nested)
            self.assertEqual(result.returncode, 1)
            error, types = json.loads(result.stdout)["results"]
            self.assertEqual(error["diagnostic"]["code"], "type")
            self.assertEqual(types, {"phase": "types", "id": other.name, "status": "failed"})
        manifest = self.work / "gilt.json"
        manifest.write_text(json.dumps(json.loads(manifest.read_text()) | {"sources": [other.name]}))
        for tool in (self.tool, self.reference()):
            result = run(tool, "check", "--json", cwd=nested)
            self.assertEqual(result.returncode, 1)
            self.assertEqual(json.loads(result.stdout)["results"][-1]["id"], other.name)

    def test_installed_transfer_examples(self):
        env = dict(self.direct_env(), GILT_Z3="/missing")
        source = (ROOT / "examples/transfer.gilt").read_text()
        self.source.write_text(source)
        command = (self.tool, "samples", self.source)
        passed = run(*command, env=env, check=True)
        self.assertIn("examples passed: 7", passed.stdout)
        self.assertNotIn("solver checks", passed.stdout)
        for cmd, count in [("test", 7), ("check", 0)]:
            incomplete = run(self.tool, cmd, self.source, "--json", env=env)
            self.assertEqual(incomplete.returncode, 1, incomplete.stderr)
            report = json.loads(incomplete.stdout)
            self.assertEqual((report["status"], report["tests_passed"]), ("failed", count))
            self.assertIn("inconclusive", [row["status"] for row in report["functions"]])
        rejected = run(*command, "--exhaustive", env=env)
        self.assertNotEqual(rejected.returncode, 0)
        self.assertNotIn("examples passed", rejected.stdout)
        broken = source.replace("== 20))", "== 21))", 1)
        self.source.write_text(broken)
        failed = run(*command, env=env)
        self.assertEqual(failed.returncode, 1)
        self.assertIn(str(self.source), failed.stderr)
        self.assertIn("test denied_authorization", failed.stderr)
        start = broken.index("((debit", broken.index("test denied_authorization"))
        end = broken.index("\n", start)
        self.assertIn(f"bytes {start}..{end}", failed.stderr)
        self.assertNotIn("examples passed", failed.stdout)

    def test_sample_execution(self):
        env = dict(self.direct_env(), GILT_Z3="/missing")
        command = (self.tool, "samples", self.source)
        for name in ("tail.gilt", "unions.gilt", "recovery.gilt"):
            self.source.write_bytes((ROOT / "examples" / name).read_bytes())
            run(*command, env=env, check=True)
        source = """
        fn identity(x:u64)->u64
            requires x>0;
            ensures result*result/x==x;
            ensures (0-x)%2==0-1;
            ensures (0-x)/2==0-9223372036854775807;
            ensures x+1>x;
        { x }
        fn inc(x:u8)->u8 requires x>0; { x+1 }
        fn down(n:u8)->u8 ensures result==n; decreases n;
        { if n==0 { 0 } else { down(n-1) } }
        test wide { identity(18446744073709551615)==18446744073709551615 }
        test guarded { true || inc(255)==0 }
        """
        self.source.write_text(source)
        run(*command, env=env, check=True)
        for expr in ("inc(255)==0", "inc(0)==1", "identity(2)==2", "1/0==0", "down(1)==0"):
            with self.subTest(expr=expr):
                self.source.write_text(source + "test unsafe { " + expr + " }")
                failed = run(*command, env=env)
                self.assertNotEqual(failed.returncode, 0)
                self.assertIn("test unsafe", failed.stderr)

    @unittest.skipUnless(platform.system() == "Linux" and platform.machine() == "x86_64",
                         "requires Linux x86-64")
    def test_gilt_samples_driver(self):
        source = self.work / "named examples.gilt"
        program = "fn f(x:u8)->u8 { x } test zero { f(0)==0 }"
        for backend in ("c", "direct"):
            stage = self.work / backend
            run(self.tool, "rebuild", stage, "--backend", backend, check=True)
            check_stage(stage)
            stage = stage.rename(self.work / f"moved {backend}")
            driver = stage / "gilt-driver"
            for text, status, message in (
                (program, 0, "examples passed: 1"),
                (program.replace("f(0)", "f(1)"), 1, "test zero failed at bytes"),
                (program.replace("f(0)", "missing(0)"), 2, "missing"),
                (program, 0, "examples passed: 1"),
            ):
                source.write_text(text)
                expected = run(self.tool, "samples", source, cwd=self.work)
                actual = run(driver, "samples", source, cwd=self.work, env={"PATH": ""})
                self.assertEqual(actual.returncode, status, actual.stderr)
                self.assertIn(message, actual.stderr if status else actual.stdout)
                self.assertEqual((actual.returncode, actual.stdout, actual.stderr),
                                 (expected.returncode, expected.stdout, expected.stderr))
                for closed in ("0<&-", "1>&-", "2>&-", "0<&- 1>&-", "0<&- 2>&-",
                               "1>&- 2>&-", "0<&- 1>&- 2>&-"):
                    with self.subTest(backend=backend, closed=closed, status=status):
                        result = run("/bin/sh", "-c", f'exec "$@" {closed}', "sh",
                                     "./gilt-driver", "samples", source, cwd=stage, env={"PATH": ""})
                        self.assertEqual(result.returncode, status, result.stderr)
                        self.assertEqual(result.stdout, "" if "1>&-" in closed else expected.stdout)
                        self.assertEqual(result.stderr, "" if "2>&-" in closed else expected.stderr)
            for args in ((), ("",), ("-bad",), (source, source), ("a" * 65537,)):
                expected = run(self.tool, "samples", *args, cwd=self.work)
                actual = run(driver, "samples", *args, cwd=self.work, env={"PATH": ""})
                self.assertEqual(actual.returncode, 2)
                self.assertEqual(actual.stderr, expected.stderr)
            for key, value in (("GILT_TOKEN_BYTES", "1"), ("GILT_ARITHMETIC_WORDS", "0")):
                expected = run(self.tool, "samples", source, env=dict(os.environ, **{key: value}))
                actual = run(driver, "samples", source, env={"PATH": "", key: value})
                self.assertEqual(actual.returncode, 2, actual.stdout)
                self.assertEqual(actual.stderr, expected.stderr)
            source.write_text(" " * 65537 + program)
            self.assertEqual(run(driver, "samples", source, env={"PATH": ""}, check=True).stdout,
                             "examples passed: 1\n")
            (stage / "samples").unlink()
            missing = run(driver, "samples", source, env={"PATH": ""})
            self.assertEqual(missing.returncode, 2)
            self.assertIn(str(stage / "samples"), missing.stderr)
            write_exit_tool(stage / "samples", 1)
            failed = run(driver, "samples", source, env={"PATH": ""})
            self.assertEqual(failed.returncode, 2)
            self.assertEqual(failed.stderr, f"gilt: {source}: example execution failed or timed out\n")

    def test_project_discovery_stops_at_first_marker(self):
        driver = self.tool
        root = self.work / "project"
        env = {"PATH": ""}
        run(driver, "init", root, env=env, check=True)
        (self.work / "gilt.json").symlink_to("gilt.json")
        (root / ".git").symlink_to(".git")
        result = run(driver, "check", cwd=root / "src", env=env)
        self.assertEqual((result.returncode, result.stdout, result.stderr),
                         (0, "passed  types  src/main.gilt\ncheck: passed\n", ""))
        (root / ".git").unlink()
        (root / ".git").mkdir()
        (root / "gilt.json").unlink()
        blocked = run(driver, "check", "--json", cwd=root / "src", env=env)
        self.assertEqual(blocked.returncode, 2)
        self.assertIn("no gilt.json found", json.loads(blocked.stdout)["results"][0]["detail"])

    @unittest.skipUnless(platform.system() == "Linux" and platform.machine() == "x86_64",
                         "requires Linux x86-64")
    def test_native_staticlib(self):
        reviewed = ("fn echo(x:u8)->u8 requires x>0; ensures result==x; {x}\n"
                    "fn answer(x:u8)->u8 requires x>0; ensures result==42; {42}\n")
        self.trusted.write_text(reviewed)
        baseline = self.work / "trusted.json"
        run(self.tool, "baseline", self.trusted, "--out", baseline, check=True)
        args = (self.tool, "build", self.source, "--baseline", baseline,
                "--target", "all", "--emit", "staticlib", "--out", self.out, "--json")
        env = {"PATH": "", "GILT_Z3": shutil.which("z3")}
        self.source.write_text(reviewed)
        report = json.loads(run(*args, env=env, check=True).stdout)
        self.assertEqual(report["source_proof"]["status"], "passed")
        self.assertEqual(report["targets"], ["native"])
        self.assertEqual(report, json.loads((self.out / "build.json").read_bytes()))
        self.assertEqual([a["path"] for a in report["artifacts"]], ["libprogram.a", "program.h"])
        for artifact in report["artifacts"]:
            self.assertEqual(artifact["abi"], "x86_64-linux-sysv-gilt-v1")
            self.assertEqual(artifact["execution"], "not-run")
            data = (self.out / artifact["path"]).read_bytes()
            self.assertEqual(artifact["sha256"], hashlib.sha256(data).hexdigest())
        archive = self.out / "libprogram.a"
        self.assertEqual(run("ar", "t", archive, check=True).stdout.splitlines(), ["0.o", "1.o"])
        for name, expected in (("echo", 255), ("answer", 42)):
            self.static_client(archive, name, expected)
        before = {p.name: p.read_bytes() for p in self.out.iterdir()}
        self.source.write_text(reviewed.replace("{42}", "{41}"))
        self.assertEqual(run(*args, env=env).returncode, 1)
        self.assertEqual({p.name: p.read_bytes() for p in self.out.iterdir()}, before)

    @unittest.skipUnless(platform.system() == "Linux" and platform.machine() == "x86_64",
                         "requires Linux x86-64")
    def test_native_staticlib_tagged(self):
        reviewed = ("fn maybe(x:Option<u8>)->Option<u8> {x}\n"
                    "fn flag(x:bool)->bool {false}\n")
        self.source.write_text(reviewed)
        self.trusted.write_text(reviewed)
        args = (self.tool, "build", self.source, "--baseline", self.trusted,
                "--target", "native", "--emit", "staticlib", "--out", self.out)
        refused = run(*args, "--backend", "c")
        self.assertEqual(refused.returncode, 2)
        self.assertIn("--emit staticlib requires --backend direct", refused.stderr)
        self.assertFalse(self.out.exists())
        run(*args, "--backend", "direct", check=True)
        caller = """#include "program.h"
#include <stddef.h>
#include <string.h>
_Static_assert(sizeof(gilt_tagged_v1) == 16 && _Alignof(gilt_tagged_v1) == 8, "layout");
_Static_assert(offsetof(gilt_tagged_v1, payload) == 8, "payload");
int main(void) {
    uint8_t flag = 17;
    if (gilt_v1_flag(2, &flag) != 1 || flag != 17 || gilt_v1_flag(1, &flag) || flag) return 1;
    gilt_tagged_v1 input = {0, {0}, 255}, out = {1, {0}, 42}, before = out;
    if (gilt_v1_maybe(input, &out) != 1 || memcmp(&out, &before, 16)) return 2;
    input.tag = 1;
    if (gilt_v1_maybe(input, &out) || memcmp(&input, &out, 16)) return 3;
}
"""
        run("gcc", "-std=c11", "-Werror", "-x", "c", "-", "-x", "none", "libprogram.a",
            "-o", "caller", cwd=self.out, input=caller, check=True)
        run("./caller", cwd=self.out, check=True)

    def static_client(self, archive, name, expected):
        client = f"""#include "program.h"
extern int32_t gilt_v1_{name}(uint8_t, uint8_t *);
int main(void) {{
    uint8_t out = 17;
    if (gilt_v1_{name}(255, 0) != 1) return 1;
    if (gilt_v1_{name}(0, &out) != 2 || out != 17) return 2;
    return gilt_v1_{name}(255, &out) != 0 || out != {expected} ? 3 : 0;
}}
"""
        run("gcc", "-std=c11", "-Werror", "-I", self.out, "-x", "c", "-", "-x", "none",
            archive, "-o", "client", cwd=self.work, input=client, check=True)
        symbols = run("nm", "-g", "--defined-only", "client", cwd=self.work, check=True)
        self.assertEqual([s for s in symbols.stdout.split() if s.startswith("gilt_v1_")],
                         [f"gilt_v1_{name}"])
        run("./client", cwd=self.work, check=True)

    @unittest.skipUnless(platform.system() == "Linux" and platform.machine() == "x86_64",
                         "requires Linux x86-64")
    def test_native_driver_object(self):
        reviewed = "fn echo(x:u8)->u8 requires x>0; ensures result==x; {x}"
        self.trusted.write_text(reviewed)
        args = (self.tool, "build", self.source, "--baseline",
                self.trusted, "--emit", "object", "--out", self.out, "--json")
        env = {"PATH": "", "GILT_Z3": shutil.which("z3")}
        self.source.write_text(reviewed.replace("{x}", "{0}"))
        failed = run(*args, cwd=self.work, env=env)
        self.assertEqual(failed.returncode, 1, failed)
        self.assertFalse(self.out.exists())
        self.source.write_text(reviewed)
        built = run(*args, cwd=self.work, env=env, check=True)
        report = json.loads(built.stdout)
        self.assertEqual(report, json.loads((self.out / "build.json").read_bytes()))
        self.assertEqual([a["path"] for a in report["artifacts"]], ["program.o", "program.h"])
        for artifact in report["artifacts"]:
            self.assertEqual(artifact["backend"], "direct")
            self.assertEqual(artifact["abi"], "x86_64-linux-sysv-gilt-v1")
            data = (self.out / artifact["path"]).read_bytes()
            self.assertEqual(artifact["sha256"], hashlib.sha256(data).hexdigest())
            self.assertEqual(artifact["execution"], "not-run")
        self.link_object("""
            extern int32_t gilt_v1_echo(uint8_t, uint8_t *);
            int main(void) {
                uint8_t out = 17;
                assert(gilt_v1_echo(0, &out) == 2 && out == 17);
                assert(gilt_v1_echo(1, NULL) == 1);
                assert(gilt_v1_echo(1, &out) == 0 && out == 1);
                assert(gilt_v1_echo(255, &out) == 0 && out == 255);
            }
        """)
        before = {p.name: p.read_bytes() for p in self.out.iterdir()}
        failed = run(*args, cwd=self.work, env=env)
        self.assertEqual(failed.returncode, 2, failed)
        self.assertIn("cannot publish", json.loads(failed.stdout)["error"])
        self.assertEqual({p.name: p.read_bytes() for p in self.out.iterdir()}, before)

    @unittest.skipUnless(platform.system() == "Linux" and platform.machine() == "x86_64",
                         "requires Linux x86-64")
    def test_native_driver_object_tagged(self):
        reviewed = "fn choose(x:Result<bool,u8>)->Result<bool,u8> {x}"
        self.trusted.write_text(reviewed)
        self.source.write_text(reviewed)
        args = (self.tool, "build", self.source, "--baseline",
                self.trusted, "--emit", "object", "--backend", "direct", "--out", self.out)
        run(*args, cwd=self.work, check=True)
        self.link_object("""
            typedef struct { uint8_t tag, padding[7]; uint64_t payload; } Tagged;
            extern int32_t gilt_v1_choose(Tagged, Tagged *);
            static void reject(Tagged in) {
                Tagged out;
                memset(&out, 0xa5, sizeof out);
                unsigned char before[sizeof out];
                memcpy(before, &out, sizeof out);
                assert(gilt_v1_choose(in, &out) == 1);
                assert(memcmp(before, &out, sizeof out) == 0);
            }
            int main(void) {
                Tagged in = {0, {0}, 1}, out = {0};
                assert(gilt_v1_choose(in, NULL) == 1);
                assert(gilt_v1_choose(in, &out) == 0 && out.tag == 0 && out.payload == 1);
                in.payload = 255;
                reject(in);
                in.tag = 1;
                assert(gilt_v1_choose(in, &out) == 0 && out.tag == 1 && out.payload == 255);
                in.payload = 256;
                reject(in);
                in.payload = 0;
                in.tag = 2;
                reject(in);
                in.tag = 0;
                in.padding[6] = 1;
                reject(in);
            }
        """)

    @unittest.skipUnless(platform.system() == "Linux" and platform.machine() == "x86_64",
                         "requires Linux x86-64")
    def test_native_driver_object_header(self):
        for name, reviewed, caller in [
            ("option", "fn maybe(x:Option<u64>)->Option<u64> {x}", """
                _Static_assert(sizeof(gilt_tagged_v1) == 16, "size");
                _Static_assert(_Alignof(gilt_tagged_v1) == 8, "alignment");
                _Static_assert(offsetof(gilt_tagged_v1, payload) == 8, "payload");
                gilt_tagged_v1 in = {GILT_V1_SOME, {0}, UINT64_MAX}, out = {0};
                assert(gilt_v1_maybe(in, &out) == GILT_V1_OK);
                assert(out.tag == 1 && out.payload == UINT64_MAX);
                in.tag = GILT_V1_NONE;
                memset(&out, 0xa5, sizeof out);
                unsigned char before[sizeof out];
                memcpy(before, &out, sizeof out);
                assert(gilt_v1_maybe(in, &out) == GILT_V1_INVALID_ARGUMENT);
                assert(memcmp(before, &out, sizeof out) == 0);
                in.payload = 0;
                assert(gilt_v1_maybe(in, &out) == GILT_V1_OK);
                assert(out.tag == 0 && out.payload == 0);
            """),
            ("bool", "fn yes(x:bool)->bool {true}", """
                uint8_t out = 17;
                assert(gilt_v1_yes(2, &out) == 1 && out == 17);
                assert(gilt_v1_yes(255, &out) == 1 && out == 17);
                assert(gilt_v1_yes(0, &out) == 0 && out == 1);
                assert(gilt_v1_yes(1, &out) == 0 && out == 1);
            """),
        ]:
            with self.subTest(name=name):
                self.out = self.work / name
                self.trusted.write_text(reviewed)
                self.source.write_text(reviewed)
                run(self.tool, "build", self.source, "--baseline",
                    self.trusted, "--emit", "object", "--out", self.out, cwd=self.work, check=True)
                self.link_object(f'#include "{name}/program.h"\nint main(void) {{\n{caller}\n}}')

    @unittest.skipUnless(platform.system() == "Linux" and platform.machine() == "x86_64",
                         "requires Linux x86-64")
    def test_native_driver_object_trusted_ref(self):
        driver = self.tool
        entry, contracts = self.init_answer_project(driver)
        tree = self.commit_reviewed_project()
        args = (driver, "build", "--source", str(entry.relative_to(self.work)),
                "--trusted-ref", "HEAD", "--emit", "object", "--out", self.out, "--json")
        reviewed = contracts.read_bytes()
        contracts.write_bytes(reviewed + b"\n")
        failed = run(*args, cwd=self.work)
        self.assertEqual(failed.returncode, 2, failed)
        self.assertIn("trusted input changed: contracts.json", failed.stdout)
        self.assertFalse(self.out.exists())
        contracts.write_bytes(reviewed)
        report = json.loads(run(*args, cwd=self.work, check=True).stdout)
        self.assertIn({"phase": "trusted-tree", "id": tree, "status": "selected"},
                      report["verification"]["results"])
        self.link_object("""
            #include "app/program.h"
            int main(void) {
                uint8_t out = 0;
                assert(gilt_v1_answer(42, &out) == GILT_V1_OK && out == 42);
            }
        """)

    def test_native_driver_object_refusal(self):
        args = (self.tool, "build", self.source, "--baseline",
                self.trusted, "--emit", "object", "--out", self.out)
        for reviewed in (
            "fn sum(x:u8,y:u8)->u8 {x}",
            "fn clear(x:Option<u8>)->Option<u8> {None}",
            "fn keep(x:Option<u8>)->Option<u8> requires match x { Some(n)=>n>0, None=>false }; {x}",
            "fn echo(x:u8)->u8 requires x<42; {x}",
            "fn invert(x:u8)->u8 {255-x}",
            "fn flip(x:bool)->bool {!x}",
        ):
            with self.subTest(reviewed=reviewed):
                self.trusted.write_text(reviewed)
                self.source.write_text(reviewed)
                failed = run(*args, "--json", cwd=self.work)
                self.assertEqual(failed.returncode, 2, failed)
                report = json.loads(failed.stdout)
                self.assertEqual((report["status"], report["code"]), ("invalid", "unsupported-backend"))
                error = report.get("error", "")
                self.assertIn("unsupported object interface", error, failed)
                self.assertFalse(self.out.exists())
        failed = run(*args, "--backend", "c", cwd=self.work)
        self.assertEqual(failed.returncode, 2, failed)
        self.assertIn("requires --backend direct", failed.stderr)
        self.assertFalse(self.out.exists())

    def link_object(self, caller):
        client = self.work / "caller.c"
        client.write_text("#include <assert.h>\n#include <stddef.h>\n#include <stdint.h>\n"
                          "#include <string.h>\n" + caller)
        run("gcc", "-std=c11", client, self.out / "program.o", "-o", "caller",
            cwd=self.work, check=True)
        run("./caller", cwd=self.work, check=True)

    @unittest.skipUnless(platform.system() == "Linux" and platform.machine() == "x86_64",
                         "requires Linux x86-64")
    def test_native_driver_build(self):
        self.trusted.write_text("fn invert(x:u8)->u8 ensures result == 255-x; {255-x}")
        self.source.write_bytes(self.trusted.read_bytes())
        args = (self.tool, "build", self.source, "--baseline",
                self.trusted, "--target", "native", "--backend", "c", "--emit", "exe",
                "--out", self.out, "--json")
        result = run(*args, check=True)
        report = json.loads((self.out / "build.json").read_bytes())
        self.assertEqual(json.loads(result.stdout), report)
        self.assertEqual(report["source_proof"]["status"], "passed")
        for key in ("execution", "translation_validation", "certificate_replay"):
            self.assertEqual(report[key], "not-run")
        artifact, = report["artifacts"]
        self.assertEqual(artifact["startup"], "passed")
        for key in ("execution", "translation_validation", "certificate_replay"):
            self.assertEqual(artifact[key], "not-run")
        program = self.out / "program"
        self.assertEqual(artifact["sha256"], hashlib.sha256(program.read_bytes()).hexdigest())
        result = run(program, input="0 0\n0 1\n0 254\n0 255\n0 256\n")
        self.assertEqual((result.returncode, result.stdout), (4, "255\n254\n1\n0\n"))

    @unittest.skipUnless(platform.system() == "Linux" and platform.machine() == "x86_64",
                         "requires Linux x86-64")
    def test_native_driver_direct(self):
        reviewed = "fn previous(x:u8)->u8 requires x-1>=0; ensures result==x-1; {x-1}"
        self.trusted.write_text(reviewed)
        args = (self.tool, "build", self.source, "--baseline",
                self.trusted, "--backend", "direct", "--out", self.out, "--json")
        env = {"PATH": str(self.work / "empty"), "GILT_Z3": shutil.which("z3"),
               "CC": str(self.work / "absent")}
        self.source.write_text(reviewed.replace("{x-1}", "{x}"))
        failed = run(*args, env=env, cwd=self.work)
        self.assertEqual(failed.returncode, 1, failed)
        self.assertEqual(json.loads(failed.stdout)["source_proof"]["status"], "failed")
        self.assertFalse(self.out.exists())
        self.source.write_text(reviewed)
        result = run(*args, env=env, cwd=self.work, check=True)
        report = json.loads(result.stdout)
        self.assertEqual(report, json.loads((self.out / "build.json").read_bytes()))
        self.assertEqual({p.name for p in self.out.iterdir()}, {"program", "build.json"})
        self.assertEqual(report["source_proof"]["status"], "passed")
        self.assertFalse(report["executables_validated"])
        artifact, = report["artifacts"]
        self.assertEqual((artifact["backend"], artifact["abi"]), ("direct", "x86_64-linux"))
        self.assertEqual(artifact["startup"], "passed")
        for key in ("execution", "translation_validation", "certificate_replay"):
            self.assertEqual((report[key], artifact[key]), ("not-run", "not-run"))
        program = self.out / "program"
        self.assertEqual(artifact["sha256"], hashlib.sha256(program.read_bytes()).hexdigest())
        result = run(program, input="0 1\n0 42\n0 255\n", env=env, check=True)
        self.assertEqual(result.stdout, "0\n41\n254\n")
        for bad in ("0 0", "0 256", "0 -1", "1 42", "0"):
            result = run(program, input=bad, env=env)
            self.assertEqual((result.returncode, result.stdout), (4, ""), bad)
        failed = run(*args[:-1], env=env)
        self.assertEqual(failed.returncode, 2, failed)
        self.assertIn("cannot publish", failed.stderr)
        self.assertEqual(artifact["sha256"], hashlib.sha256(program.read_bytes()).hexdigest())

    def test_native_driver_direct_rejection(self):
        reviewed = "".join(f"fn f{i}(x:u8)->u8 {{x}}\n" for i in range(257))
        self.trusted.write_text(reviewed)
        self.source.write_text(reviewed)
        compiler = self.work / "compiler"
        compiler.write_text("#!/bin/sh\n: > invoked\nexit 1\n")
        compiler.chmod(0o700)
        args = (self.tool, "build", self.source, "--baseline",
                self.trusted, "--backend", "direct", "--out", self.out, "--json")
        before = set(self.work.iterdir())
        result = run(*args, cwd=self.work, env=dict(os.environ, CC=str(compiler)))
        self.assertEqual(result.returncode, 2, result)
        report = json.loads(result.stdout)
        self.assertEqual(report["source_proof"]["status"], "passed")
        self.assertIn("direct: at most 256 entries", report["error"])
        self.assertEqual(set(self.work.iterdir()), before)

    def test_native_driver_proof_reports(self):
        self.trusted.write_text("fn keep(x:u8)->u8 ensures result==x; {x}")
        args = (self.tool, "build", self.source, "--baseline",
                self.trusted, "--out", self.out, "--require-replay", self.work / "absent", "--json")
        solver = self.work / "solver"
        solver.write_text('#!/bin/sh\nif [ "$1" = -version ]; then echo "Z3 version test"; '
                          'else cat >/dev/null; echo garbage; fi\n')
        solver.chmod(0o700)
        for body, status in (("missing", "failed"), ("x", "incomplete")):
            with self.subTest(body=body):
                self.source.write_text(self.trusted.read_text().replace("{x}", "{" + body + "}"))
                result = run(*args, env=dict(os.environ, GILT_Z3=str(solver)))
                self.assertEqual(result.returncode, 2, result)
                report = json.loads(result.stdout)
                self.assertEqual(report["status"], "failed")
                self.assertEqual(report["source_proof"]["status"], status)
                self.assertTrue(report["source_proof"]["diagnostics"])
                self.assertFalse(report["executables_validated"])
                for key in ("execution", "translation_validation", "certificate_replay"):
                    self.assertEqual(report[key], "not-run")
                self.assertFalse(self.out.exists())

    def test_native_driver_publication(self):
        self.trusted.write_text("fn keep(x:u8)->u8 ensures result==x; {x}")
        self.source.write_bytes(self.trusted.read_bytes())
        args = (self.tool, "build", self.source, "--baseline",
                self.trusted, "--out", self.out)
        missing = run(*args, "--json", env=dict(os.environ, CC=str(self.work / "absent")))
        self.assertEqual(missing.returncode, 2)
        self.assertIn("missing C compiler", json.loads(missing.stdout)["error"])
        self.assertFalse(self.out.exists())
        compiler = self.work / "compiler"
        compiler.write_text('#!/bin/sh\nwhile [ "$1" != -o ]; do shift; done\n'
                            'echo "int main(void) { return 1; }" | gcc -x c - -o "$2"\n')
        compiler.chmod(0o700)
        startup = run(*args, env=dict(os.environ, CC=str(compiler)))
        self.assertEqual(startup.returncode, 2)
        self.assertIn("startup failed", startup.stderr)
        self.assertFalse(self.out.exists())
        shim = self.work / "interrupt.so"
        run(os.getenv("CC", "gcc"), "-shared", "-fPIC", "-x", "c", "-", "-o", shim,
            input="""#include <signal.h>
#include <stdlib.h>
#include <string.h>
#include <sys/syscall.h>
#include <unistd.h>
int openat(int dir, const char *path, int flags, unsigned mode) {
    if (!strcmp(path, "build.json") && !getenv("AT_RENAME")) raise(SIGTERM);
    return syscall(SYS_openat, dir, path, flags, mode);
}
int renameat2(int src, const char *from, int dst, const char *to, unsigned flags) {
    if (getenv("AT_RENAME")) raise(SIGTERM);
    return syscall(SYS_renameat2, src, from, dst, to, flags);
}
""", check=True)
        before = set(self.work.iterdir())
        interrupted = run(*args, env=dict(os.environ, LD_PRELOAD=str(shim)))
        self.assertEqual(interrupted.returncode, -signal.SIGTERM, interrupted)
        self.assertEqual(set(self.work.iterdir()), before)
        self.source.write_text("fn keep(x:u8)->u8 ensures result==x; {if x==255 {0} else {x}}")
        failed = run(*args)
        self.assertEqual(failed.returncode, 1, failed)
        self.assertIn("255", failed.stderr)
        failed = run(*args, "--require-replay", self.work / "absent", "--json")
        report = json.loads(failed.stdout)
        self.assertEqual(report["certificate_replay"], "not-run")
        self.assertEqual(report["source_proof"]["status"], "failed")
        self.assertEqual(set(self.work.iterdir()), before)
        self.source.write_bytes(self.trusted.read_bytes())
        committed = run(*args, env=dict(os.environ, LD_PRELOAD=str(shim), AT_RENAME="1"))
        self.assertEqual(committed.returncode, 0, committed)
        self.assertIn("startup: passed", committed.stdout)
        prior = {p.name: p.read_bytes() for p in self.out.iterdir()}
        self.assertEqual(set(prior), {"program", "program.c", "build.json"})
        self.source.write_text("fn keep(x:u8)->u8 ensures result==x; {x+0}")
        rejected = run(*args)
        self.assertEqual(rejected.returncode, 2, rejected)
        self.assertIn("cannot publish build to a new directory", rejected.stderr)
        self.assertEqual({p.name: p.read_bytes() for p in self.out.iterdir()}, prior)
        self.assertEqual(set(self.work.iterdir()), before | {self.out})

    def boolean_certificate(self):
        source = "fn flip(x: bool) -> bool requires x; ensures result == !x; { !x }\n"
        self.source.write_text(source)
        baseline = self.work / "trusted.json"
        baseline.write_text(json.dumps({
            "schema_version": 1, "semantics": "proof-pure-unsigned-v2",
            "functions": {"flip": {"parameters": [["x", "bool"]], "returns": "bool",
                                   "requires": ["x"], "ensures": ["(result == !(x))"]}},
        }))
        prefix = ("; proof-pure-unsigned-v2: flip\n(set-logic ALL)\n(set-option :timeout 5000)\n"
                  "(declare-const p0 Bool)\n(define-fun v0 () Bool p0)\n"
                  "(define-fun v1 () Bool true)\n(define-fun v2 () Bool (and true (=> true v1)))\n"
                  "(define-fun v3 () Bool (and true v0))\n(assert true)\n")
        terms = ["p0", "true", "(not v4)", "v5", "v6", "true", "p0", "true", "(not v10)",
                 "v11", "(= v8 v12)", "v14", "(and v9 v13)", "(and true (=> true v16))",
                 "(and true v15)"]
        producer = "ab" * 32
        obligation = {
            "schema_version": 1, "fragment": "boolean", "semantics": "proof-pure-unsigned-v2",
            "proof_mode": "inline", "producer_sha256": producer,
            "source_sha256": hashlib.sha256(source.encode()).hexdigest(),
            "baseline_sha256": hashlib.sha256(baseline.read_bytes()).hexdigest(),
            "function": "flip", "admission": prefix + "(assert (and v2 v3))\n(check-sat)\n",
            "violation": prefix + "".join(f"(define-fun v{i} () Bool {term})\n"
                                          for i, term in enumerate(terms, 4))
            + "(assert (or (not v2) (and v3 (not (and v7 v17 v18)))))\n(check-sat)\n",
        }
        proof = {"format": "boolean-split-v1", "obligation": obligation,
                 "witness": [True], "steps": ["0", "1", ""]}
        return source, baseline, producer, obligation, proof

    def test_native_driver_replay_checker(self):
        _, baseline, producer, _, proof = self.boolean_certificate()
        certificate = self.work / "proof.json"
        certificate.write_text(json.dumps(proof))
        driver = self.tool
        args = (driver, "build", self.source, "--baseline", baseline,
                "--require-replay", certificate, "--out", self.out, "--json")
        env = dict(self.refusal_env(), GILT_REPLAY_PRODUCER_SHA256=producer)
        checker = self.work / "checker"
        shutil.copy(driver, checker)
        disabled = self.work / "disabled"
        shutil.copyfile(driver, disabled)
        for path in (self.work / "absent", "/bin/true", "checker", "", disabled):
            result = run(*args, cwd=self.work, env=dict(env, GILT_REPLAY_CHECKER=str(path)))
            self.assertEqual(result.returncode, 1, result)
            report = json.loads(result.stdout)
            self.assertEqual(report["source_proof"]["status"], "passed")
            self.assertEqual(report["certificate_replay"], "failed")
            self.assertIn("missing or mismatched replay checker", report["error"])
            self.assertEqual(report["status"], "incomplete")
            self.assertEqual(report["replay"]["error"], report["error"])
            self.assertEqual(report["replay"]["status"], "incomplete")
            self.assertEqual(report["replay"]["code"], "missing-dependency")
            self.assertFalse(report["executables_validated"])
            for key in ("execution", "translation_validation"):
                self.assertEqual(report[key], "not-run")
            self.assertFalse(self.out.exists())
        result = run(*args, env=dict(env, GILT_REPLAY_CHECKER=str(checker)), check=True)
        self.assertEqual(json.loads(result.stdout)["certificate_replay"], "passed")

    @unittest.skipIf(MISSING, "missing " + ", ".join(MISSING))
    def test_driver_wasm_module(self):
        reviewed = """fn previous(x:u8)->u8 ensures result<=x; {if x==0 {0} else {x-1}}
fn echo(x:u16)->u16 {x}
fn large(x:u64)->u64 {x}
fn choose(x:Result<bool,u64>)->Result<bool,u64> {x}
fn maybe(x:Option<u8>)->Option<u8> {x}
test one {previous(1)==0}
"""
        self.trusted.write_text(reviewed)
        self.source.write_text(reviewed)
        args = (self.tool, "build", self.source, "--baseline",
                self.trusted, "--target", "wasm", "--out", self.out)
        built = run(*args, "--json", cwd=self.work, check=True)
        report = json.loads(built.stdout)
        self.assertEqual(report, json.loads((self.out / "build.json").read_bytes()))
        self.assertEqual(report["source_proof"]["status"], "passed")
        artifact, = report["artifacts"]
        module = self.out / "program.wasm"
        self.assertEqual(artifact, {
            "path": module.name, "target": "wasm", "backend": "c",
            "abi": "gilt-wasm-v1", "emit": "module", "startup": "not-run",
            "sha256": hashlib.sha256(module.read_bytes()).hexdigest(),
            "certificate_replay": "not-run", "execution": "not-run",
            "translation_validation": "not-run",
        })
        self.assertEqual(set(self.out.iterdir()), {module, self.out / "build.json"})
        run("node", "--input-type=module", "-e", """
            import assert from 'node:assert/strict';
            import {readFileSync} from 'node:fs';
            const {instance} = await WebAssembly.instantiate(readFileSync('program.wasm'));
            const {previous, echo, large, choose, maybe} = instance.exports;
            assert.equal(previous(0), 0);
            assert.equal(previous(255), 254);
            assert.equal(echo(65535), 65535);
            assert.equal(large(0n), 0n);
            assert.equal(large(18446744073709551615n), -1n);
            assert.deepEqual(choose(0, 1n), [0, 1n]);
            assert.deepEqual(choose(1, 18446744073709551615n), [1, -1n]);
            assert.deepEqual(maybe(0, 0), [0, 0]);
            assert.deepEqual(maybe(1, 255), [1, 255]);
            assert.throws(() => previous(256), WebAssembly.RuntimeError);
            assert.throws(() => echo(-1), WebAssembly.RuntimeError);
            assert.throws(() => choose(0, 2n), WebAssembly.RuntimeError);
            assert.throws(() => maybe(2, 0), WebAssembly.RuntimeError);
        """, cwd=self.out, check=True)
        before = {p.name: p.read_bytes() for p in self.out.iterdir()}
        failed = run(*args, "--json", cwd=self.work)
        self.assertEqual(failed.returncode, 2, failed)
        self.assertEqual(json.loads(failed.stdout)["startup"], "not-run")
        self.assertEqual({p.name: p.read_bytes() for p in self.out.iterdir()}, before)
        failed = run(*args, "--require-replay", self.work / "absent", "--json", cwd=self.work)
        self.assertEqual(failed.returncode, 1, failed)
        report = json.loads(failed.stdout)
        self.assertEqual(report["source_proof"]["status"], "passed")
        self.assertEqual(report["certificate_replay"], "failed")
        self.assertEqual(report["startup"], "not-run")
        self.assertNotIn("artifacts", report)
        self.assertEqual({p.name: p.read_bytes() for p in self.out.iterdir()}, before)
        shutil.rmtree(self.out)
        built = run(*args, "--emit", "module", cwd=self.work, check=True)
        self.assertIn("startup: not-run", built.stdout)

    @unittest.skipIf(MISSING, "missing " + ", ".join(MISSING))
    def test_wasm_integer_exports(self):
        reviewed = """fn widen(x:u32)->u64 {0}
fn signed(x:i32)->i64 {0}
fn byte(x:i8)->i8 {0}
fn word(x:int16)->int16 {0}
fn narrow(x:u16)->i8 {0}
fn reflect(x:i64)->i64 {0}
fn unsigned(x:u64)->u64 {0}
fn twice(x:i32)->i64 {0}
fn remainder(x:i64)->i64 {0}
"""
        self.trusted.write_text(reviewed)
        self.source.write_text("""fn widen(x:u32)->u64 {convert<u64>(x)}
fn signed(x:i32)->i64 {convert<i64>(x)}
fn byte(x:i8)->i8 {x/2}
fn word(x:int16)->int16 {x%3}
fn narrow(x:u16)->i8 {if x<=127 {convert<i8>(x)} else {-128}}
fn reflect(x:i64)->i64 {if x == -9223372036854775808 {x} else {-x}}
fn unsigned(x:u64)->u64 {x}
fn twice(x:i32)->i64 {convert<i64>(x)*2}
fn remainder(x:i64)->i64 {x % -1}
""")
        run(self.tool, "build", self.source, "--baseline", self.trusted,
            "--target", "wasm", "--out", self.out, check=True)
        run("node", "-e", """
            const a = require('node:assert/strict');
            const bytes = require('node:fs').readFileSync('program.wasm');
            const p = new WebAssembly.Instance(new WebAssembly.Module(bytes)).exports;
            a.deepEqual(Object.keys(p).filter(k => typeof p[k] === 'function').sort(),
                ['byte','narrow','reflect','remainder','signed','twice','unsigned','widen','word']);
            for (const x of [0, 2147483648, 4294967295]) a.equal(p.widen(x), BigInt(x));
            a.equal(p.signed(-2147483648), -2147483648n);
            a.equal(p.twice(-2147483648), -4294967296n);
            a.equal(p.twice(2147483647), 4294967294n);
            for (let x = -128; x <= 127; ++x) a.equal(p.byte(x), Math.trunc(x/2) || 0);
            a.equal(p.word(-32768), -2);
            a.equal(p.narrow(127), 127);
            a.equal(p.narrow(65535), -128);
            for (const [fn, lo, hi] of [[p.byte,-128,127],[p.word,-32768,32767],[p.narrow,0,65535]])
                for (const x of [lo-1, hi+1]) a.throws(() => fn(x), WebAssembly.RuntimeError);
            const min = -(1n << 63n);
            a.equal(p.remainder(min), 0n);
            for (const x of [min, min+1n, -1n, 0n, -min-1n])
                a.equal(p.reflect(x), x === min ? min : -x);
            for (const x of [0n, 9007199254740993n, 1n<<63n, (1n<<64n)-1n])
                a.equal(BigInt.asUintN(64, p.unsigned(x)), x);
        """, cwd=self.out, check=True)
        shutil.rmtree(self.out)
        self.source.write_text(self.source.read_text().replace("x<=127", "x<=128"))
        failed = run(self.tool, "build", self.source, "--baseline", self.trusted,
                     "--target", "wasm", "--out", self.out, "--json")
        self.assertEqual(failed.returncode, 1, failed)
        self.assertIn("128", failed.stdout)
        self.assertFalse(self.out.exists())

    @unittest.skipIf(MISSING, "missing " + ", ".join(MISSING))
    def test_runtime_wasm_module(self):
        self.source.write_text("""fn narrow(x:u16)->u8 {convert<u8>(x)}
fn increment(x:u64)->u64 {x+1}
fn quotient(x:u64,y:u64)->u64 {x/y}
fn maybe(x:Option<u8>)->Option<u8> {x}
""")
        command = (self.tool, "runtime", self.source, "--emit", "module", "--out", self.out)
        report = json.loads(run(*command, check=True).stdout)
        self.assertEqual(report, json.loads((self.out / "build.json").read_bytes()))
        self.assertIsNone(report["source_proof"])
        self.assertIsNone(report["baseline_sha256"])
        self.assertEqual(report["evidence_kind"], "runtime-checks-only")
        self.assertEqual(report["source_sha256"], hashlib.sha256(self.source.read_bytes()).hexdigest())
        self.assertEqual([(a["target"], a["abi"]) for a in report["artifacts"]],
                         [("web", "gilt-js-v2"), ("wasm", "gilt-wasm-v1")])
        for artifact in report["artifacts"]:
            self.assertEqual(artifact["sha256"], hashlib.sha256((self.out / artifact["path"]).read_bytes()).hexdigest())
        run("node", "--input-type=module", "-e", """
            import assert from 'node:assert/strict';
            import {readFileSync} from 'node:fs';
            import * as js from './program.mjs';
            const {instance} = await WebAssembly.instantiate(readFileSync('program.wasm'));
            for (const [p, trap] of [[js, RangeError], [instance.exports, WebAssembly.RuntimeError]]) {
                for (let x = 0; x < 256; ++x) assert.equal(p.narrow(x), x);
                for (const x of [-1, 256, 65535, 65536]) assert.throws(() => p.narrow(x), trap);
                assert.throws(() => p.increment((1n<<64n)-1n), trap);
                assert.throws(() => p.quotient(9n,0n), trap);
                assert.equal(p.quotient(9n,2n), 4n);
            }
            const {maybe} = instance.exports;
            assert.deepEqual(maybe(1,255), [1,255]);
            for (const args of [[0,1],[2,0],[1,256]])
                assert.throws(() => maybe(...args), WebAssembly.RuntimeError);
        """, cwd=self.out, check=True)
        before = {p.name: p.read_bytes() for p in self.out.iterdir()}
        self.assertEqual(run(*command).returncode, 2)
        self.assertEqual({p.name: p.read_bytes() for p in self.out.iterdir()}, before)

    def test_runtime_wasm_rejections(self):
        for source in ("program {print(1);}", "fn f(x:u8)->u8 ensures result==x; {x}",
                       "fn f(x:u8)->u8 requires x>0; {x}", "fn f<T>(x:T)->T {x}",
                       "fn f(x:u8)->u8 decreases x; {if x==0 {0} else {f(x-1)}}",
                       "fn f(x:string)->string {x}"):
            self.source.write_text(source)
            result = run(self.tool, "runtime", self.source, "--out", self.out, "--emit", "module")
            self.assertEqual(result.returncode, 2, result)
            self.assertIn("module", result.stderr)
            self.assertFalse(self.out.exists())
        self.source.write_text("fn f(x:u8)->u8 {x}")
        for flags in (("--verify",), ("--backend", "c"), ("--backend", "direct")):
            result = run(self.tool, "runtime", self.source, "--emit", "module", *flags, "--out", self.out)
            self.assertEqual(result.returncode, 2, result)
            self.assertFalse(self.out.exists())

    def test_driver_wasm_rejections(self):
        params = ",".join(f"x{i}:Option<u8>" for i in range(500))
        for reviewed, reason in (
            ("fn prev(x:u8)->u8 requires x>0; {x-1}", "wasm requires total functions"),
            ("fn echo(x:string)->string {x}", "installed Wasm driver does not support string"),
            (f"fn wide({params},y:bool)->bool {{y}}", "exceeds 1000 parameter slots"),
        ):
            with self.subTest(reason=reason):
                self.trusted.write_text(reviewed)
                self.source.write_text(reviewed)
                failed = run(self.tool, "build", self.source,
                             "--baseline", self.trusted, "--target", "wasm", "--out", self.out,
                             "--json", cwd=self.work)
                self.assertEqual(failed.returncode, 2, failed)
                report = json.loads(failed.stdout)
                self.assertEqual(report["source_proof"]["status"], "passed")
                self.assertIn(reason, report["error"])
                self.assertEqual(report["startup"], "not-run")
                self.assertFalse(self.out.exists())

    def test_driver_wasm_invalid_linker_output(self):
        reviewed = "fn echo(x:u8)->u8 {x}"
        self.trusted.write_text(reviewed)
        self.source.write_text(reviewed)
        args = (self.tool, "build", self.source, "--baseline",
                self.trusted, "--target", "wasm", "--out", self.out, "--json")
        compiler = self.work / "clang"
        compiler.write_text("#!/bin/sh\nprintf object\n")
        compiler.chmod(0o755)
        linker = self.work / "wasm-ld"
        env = dict(os.environ, PATH=f"{self.work}:{os.environ['PATH']}")
        before = {"program.wasm": b"\x00asm\x01\x00\x00\x00", "build.json": b"{}\n"}
        for existing in (False, True):
            if existing:
                self.out.mkdir()
                for name, content in before.items():
                    (self.out / name).write_bytes(content)
            for data in ("garbage", r"\000asm\001\000\000\000\001\002"):
                with self.subTest(data=data, existing=existing):
                    linker.write_text(f"#!/bin/sh\nprintf '{data}'\n")
                    linker.chmod(0o755)
                    failed = run(*args, cwd=self.work, env=env)
                    self.assertEqual(failed.returncode, 2, failed)
                    report = json.loads(failed.stdout)
                    self.assertIn("invalid Wasm", report["error"])
                    self.assertEqual(report["startup"], "not-run")
                    self.assertNotIn("artifacts", report)
                    if existing:
                        self.assertEqual({p.name: p.read_bytes() for p in self.out.iterdir()}, before)
                    else:
                        self.assertFalse(self.out.exists())

    def test_driver_wasm_tools(self):
        reviewed = "fn echo(x:u8)->u8 ensures result==x; {x}"
        self.trusted.write_text(reviewed)
        args = (self.tool, "build", self.source, "--baseline",
                self.trusted, "--target", "wasm", "--out", self.out, "--json")
        self.source.write_text(reviewed.replace("{x}", "{0}"))
        failed = run(*args, cwd=self.work)
        self.assertEqual(failed.returncode, 1, failed)
        report = json.loads(failed.stdout)
        self.assertEqual(report["source_proof"]["status"], "failed")
        self.assertEqual(report["startup"], "not-run")
        self.assertFalse(self.out.exists())
        self.source.write_text(reviewed)
        for flags in (("--emit", "exe"), ("--emit", "object"), ("--backend", "c"),
                      ("--backend", "direct")):
            self.assertEqual(run(*args, *flags, cwd=self.work).returncode, 2)
            self.assertFalse(self.out.exists())
        env = dict(os.environ, PATH=str(self.work), GILT_Z3=shutil.which("z3"))
        for tool in ("clang", "wasm-ld"):
            for status, message in ((None, f"missing {tool}"), (1, f"{tool} failed"),
                                    (0, f"{tool} failed")):
                with self.subTest(tool=tool, status=status):
                    path = self.work / tool
                    if status is not None:
                        write_exit_tool(path, status)
                    failed = run(*args, cwd=self.work, env=env)
                    self.assertEqual(failed.returncode, 2, failed)
                    report = json.loads(failed.stdout)
                    self.assertIn(message, report["error"])
                    self.assertEqual(report["startup"], "not-run")
                    self.assertEqual(report["execution"], "not-run")
                    self.assertNotIn("artifacts", report)
                    self.assertFalse(self.out.exists())
                path.unlink(missing_ok=True)
            if tool == "clang":
                if not shutil.which("clang"):
                    self.skipTest("need clang to reach wasm-ld")
                path.symlink_to(shutil.which("clang"))
        if shutil.which("wasm-ld"):
            path.symlink_to(shutil.which("wasm-ld"))
            failed = run(*args, cwd=self.work, env=env)
            self.assertEqual(failed.returncode, 2, failed)
            report = json.loads(failed.stdout)
            self.assertIn("missing Node.js", report["error"])
            self.assertEqual(report["startup"], "not-run")
            self.assertFalse(self.out.exists())

    def test_driver_group_artifacts(self):
        source = "fn previous(x:u8)->u8 ensures result<=x; {if x==0 {0} else {x-1}}"
        self.trusted.write_text(source)
        self.source.write_text(source)
        result = run(self.tool, "build", self.source, "--baseline",
                     self.trusted, "--target", "web", *TARGETS, "--out", self.out,
                     "--json", cwd=self.work, check=True)
        report = json.loads(result.stdout)
        self.assertEqual(report, json.loads((self.out / "build.json").read_bytes()))
        self.assertEqual(report["source_proof"]["status"], "passed")
        expected = [("native", "program", "c", "passed"),
                    ("web", "program.mjs", "javascript", "passed")]
        if not MISSING:
            expected.append(("wasm", "program.wasm", "c", "not-run"))
        for artifact, row in zip(report["artifacts"], expected, strict=True):
            self.assertEqual(tuple(artifact[k] for k in ("target", "path", "backend", "startup")), row)
            data = (self.out / row[1]).read_bytes()
            self.assertEqual(artifact["sha256"], hashlib.sha256(data).hexdigest())
            for key in ("certificate_replay", "execution", "translation_validation"):
                self.assertEqual(artifact[key], "not-run")
        native = run(self.out / "program", input="0 0\n0 255\n", check=True)
        self.assertEqual(native.stdout, "0\n254\n")
        run("node", "--input-type=module", "-e", """
            import assert from 'node:assert/strict';
            import {previous} from './program.mjs';
            assert.deepEqual([previous(0), previous(255)], [0, 254]);
        """, cwd=self.out, check=True)
        if not MISSING:
            run("node", "--input-type=module", "-e", """
                import assert from 'node:assert/strict';
                import {readFileSync} from 'node:fs';
                const {instance} = await WebAssembly.instantiate(readFileSync('program.wasm'));
                const {previous} = instance.exports;
                assert.deepEqual([previous(0), previous(255)], [0, 254]);
            """, cwd=self.out, check=True)

    def test_driver_group_failure_preserves_outputs(self):
        source = "fn identity(x:u8)->u8 ensures result==x; {x}"
        self.trusted.write_text(source)
        self.source.write_text(source)
        previous = self.work / "previous"
        previous.mkdir()
        (previous / "program").write_bytes(b"previous executable")
        (previous / "build.json").write_bytes(b"previous report")
        before = {p.name: p.read_bytes() for p in previous.iterdir()}
        node = self.work / "node"
        write_exit_tool(node, 1)
        env = dict(os.environ, PATH=f"{self.work}:{os.environ['PATH']}",
                   GILT_TRANSLATION_CHECKER=str(self.work / "missing"))
        for out in (self.out, previous):
            args = (self.tool, "build", self.source, "--baseline",
                    self.trusted, "--target", "all", "--out", out, "--json")
            failed = run(*args, cwd=self.work, env=env)
            self.assertEqual(failed.returncode, 2, failed)
            report = json.loads(failed.stdout)
            self.assertEqual(report["source_proof"]["status"], "passed")
            self.assertEqual(report["error"], "web startup failed")
            self.assertEqual(report["attempts"], [
                {"target": "native", "startup": "passed"},
                {"target": "web", "startup": "failed"}])
            self.assertEqual(report["startup"], "failed")
            self.assertNotIn("artifacts", report)
            blocked = run(*args, "--require-translation-validation", cwd=self.work, env=env)
            self.assertEqual(blocked.returncode, 2, blocked)
            self.assertIn("requires one native direct executable", blocked.stdout)
            self.assertFalse(self.out.exists())
            self.assertEqual({p.name: p.read_bytes() for p in previous.iterdir()}, before)
            self.assertFalse(list(self.work.glob(".gilt.*")))
        refused = run(self.tool, "build", self.source, "--baseline",
                      self.trusted, *NATIVE_WEB, "--out", previous, cwd=self.work)
        self.assertEqual(refused.returncode, 2, refused)
        self.assertIn("cannot publish", refused.stderr)
        self.assertEqual({p.name: p.read_bytes() for p in previous.iterdir()}, before)
        self.assertFalse(list(self.work.glob(".gilt.*")))

    def test_driver_project_modules_require_both_targets(self):
        driver = self.tool
        entry, _ = self.init_answer_project(driver)
        args = (driver, "build", "--source", "src/answer.gilt", "--target", "all",
                "--emit", "module", "--out", self.out)
        node = self.work / "node"
        node.write_text('#!/bin/sh\n"$REAL_NODE" "$@" && touch "$LOADED"\n')
        node.chmod(0o700)
        loaded = self.work / "loaded"
        write_exit_tool(self.work / "clang", 1)
        env = dict(os.environ, PATH=f"{self.work}:{os.environ['PATH']}",
                   REAL_NODE=shutil.which("node"), LOADED=str(loaded), CC="missing-cc")
        failed = run(*args, cwd=entry.parent, env=env)
        self.assertEqual(failed.returncode, 2, failed)
        self.assertIn("clang failed", failed.stderr)
        self.assertTrue(loaded.exists())
        failed = run(*args, "--json", cwd=entry.parent, env=env)
        self.assertEqual(failed.returncode, 2, failed)
        report = json.loads(failed.stdout)
        self.assertEqual(report["attempts"], [
            {"target": "web", "startup": "passed"},
            {"target": "wasm", "startup": "not-run"}])
        self.assertNotIn("artifacts", report)
        self.assertFalse(self.out.exists())
        self.assertFalse(list(self.work.glob(".gilt.*")))
        if not MISSING:
            built = run(*args, cwd=entry.parent, env=dict(os.environ, CC="missing-cc"), check=True)
            self.assertIn("target: web; backend: javascript; startup: passed", built.stdout)
            self.assertIn("target: wasm; backend: c; startup: not-run", built.stdout)
            report = json.loads((self.out / "build.json").read_bytes())
            self.assertEqual(report["verification"]["exit"], 0)
            self.assertEqual([a["target"] for a in report["artifacts"]], ["web", "wasm"])
            self.assertFalse((self.out / "program").exists())

    def test_driver_web_module(self):
        reviewed = ("fn previous(x:u8)->u8 requires x>0; ensures result==x-1; {x-1}\n"
                    "fn choose(x:Result<bool,u64>)->Result<bool,u64> {x}\n"
                    "fn maybe(x:Option<u8>)->Option<u8> {x}\n"
                    "test one {previous(1)==0}\n")
        self.trusted.write_text(reviewed)
        self.source.write_text(reviewed)
        args = (self.tool, "build", self.source, "--baseline",
                self.trusted, "--target", "web", "--out", self.out, "--json")
        built = run(*args, cwd=self.work, check=True)
        report = json.loads(built.stdout)
        self.assertEqual(report, json.loads((self.out / "build.json").read_bytes()))
        self.assertEqual(report["source_proof"]["status"], "passed")
        artifact, = report["artifacts"]
        self.assertEqual(artifact, {
            "path": "program.mjs", "target": "web", "backend": "javascript",
            "abi": "gilt-js-v2", "emit": "module", "startup": "passed",
            "sha256": hashlib.sha256((self.out / "program.mjs").read_bytes()).hexdigest(),
            "certificate_replay": "not-run", "execution": "not-run",
            "translation_validation": "not-run",
        })
        run("node", "--input-type=module", "-e", """
            import assert from 'node:assert/strict';
            import {previous, choose, maybe} from './program.mjs';
            assert.equal(previous(1), 0);
            assert.equal(previous(255), 254);
            assert.deepEqual(choose([0, false]), [0, false]);
            assert.deepEqual(choose([1, 18446744073709551615n]), [1, 18446744073709551615n]);
            assert.deepEqual(maybe([0, 0n]), [0, 0n]);
            assert.deepEqual(maybe([1, 255]), [1, 255]);
            assert.throws(() => maybe([1, 255n]));
            assert.throws(() => previous(1, 2));
            for (const x of [0, -1, 256, 1.5, 1n, true, undefined])
                assert.throws(() => previous(x));
            for (const x of [[0, 0], [1, 1], [1, 2n**64n], [2, 0n], [0], null])
                assert.throws(() => choose(x));
        """, cwd=self.out, check=True)
        before = {p.name: p.read_bytes() for p in self.out.iterdir()}
        failed = run(*args, cwd=self.work)
        self.assertEqual(failed.returncode, 2, failed)
        self.assertIn("cannot publish", json.loads(failed.stdout)["error"])
        self.assertEqual({p.name: p.read_bytes() for p in self.out.iterdir()}, before)

    def test_driver_web_integers(self):
        reviewed = """fn echo(x:u16)->uint16 {x}
fn packet(x:uint16)->byte {if x<=255 {convert<uint8>(x)} else {0}}
fn octet(x:byte)->uint8 {x}
fn large(x:uint64)->u64 {x}
test maximum {echo(65535)==65535}
"""
        self.trusted.write_text(reviewed)
        self.source.write_text(reviewed)
        run(self.tool, "build", self.source, "--baseline",
            self.trusted, "--target", "web", "--out", self.out, cwd=self.work, check=True)
        run("node", "--input-type=module", "-e", """
            import assert from 'node:assert/strict';
            import {echo, packet, octet, large} from './program.mjs';
            assert.equal(echo(65535), 65535);
            assert.equal(echo(0), 0);
            assert.equal(packet(255), 255);
            assert.equal(packet(256), 0);
            assert.equal(octet(255), 255);
            assert.equal(large(18446744073709551615n), 18446744073709551615n);
            for (const x of [-1, 65536, 65535n, 0.5, NaN, Infinity, '1', true, null]) {
                assert.throws(() => echo(x));
                assert.throws(() => packet(x));
            }
            for (const x of [256, 255n, -1, 1.5]) assert.throws(() => octet(x));
            for (const x of [1, -1n, 2n**64n, '1']) assert.throws(() => large(x));
        """, cwd=self.out, check=True)

    def test_driver_web_integer_parameters(self):
        reviewed = """fn reading(old:int32, current:i32)->i32 ensures result==current; {current}
fn offset(n:uint32)->u32 {n}
fn delta(n:int64)->i64 ensures n==result; {n}
fn agreed(x:i8,y:int8)->i8 requires x==y; ensures result==x; ensures y==result; {y}
"""
        self.trusted.write_text(reviewed)
        self.source.write_text(reviewed)
        built = self.build(("--target", "web", "--json"), check=True)
        self.assertEqual(json.loads(built.stdout)["source_proof"]["status"], "passed")
        run("node", "--input-type=module", "-e", """
            import assert from 'node:assert/strict';
            import {reading, offset, delta, agreed} from './program.mjs';
            assert.equal(reading(0, -2147483648), -2147483648);
            assert.equal(reading(-1, 2147483647), 2147483647);
            assert.equal(offset(4294967295), 4294967295);
            assert.equal(delta(-9223372036854775808n), -9223372036854775808n);
            assert.equal(agreed(-128, -128), -128);
            assert.throws(() => agreed(127, 126));
            assert.throws(() => agreed(128, 128));
            for (const x of [-2147483649, 2147483648, 1n, true, null, {}, NaN, 0.1])
                assert.throws(() => reading(x, 0));
            for (const x of [-1, 4294967296, '0', 0n]) assert.throws(() => offset(x));
            for (const x of [-9223372036854775809n, 9223372036854775808n, 1])
                assert.throws(() => delta(x));
        """, cwd=self.out, check=True)

    def test_driver_web_integer_proof_preserves_output(self):
        reviewed = "fn reading(old:i16,current:i16)->i16 ensures result==current; {current}"
        self.trusted.write_text(reviewed)
        self.source.write_text(reviewed)
        flags = ("--target", "web", "--emit", "module", "--json")
        self.build(flags, check=True)
        before = {p.name: p.read_bytes() for p in self.out.iterdir()}
        for change, field, reason in (
            (reviewed.replace("i16", "u16"), "message", "contract or test changed"),
            (reviewed.replace("{current}", "{old}"), "expression", "result==current"),
        ):
            with self.subTest(change=change):
                self.source.write_text(change)
                failed = self.build(flags)
                self.assertEqual(failed.returncode, 1, failed)
                proof = json.loads(failed.stdout)["source_proof"]
                self.assertEqual(proof["status"], "failed")
                diagnostic, = proof["diagnostics"]
                self.assertEqual(diagnostic[field], reason)
                if field == "expression":
                    inputs = diagnostic["counterexample"]
                    self.assertNotEqual(inputs["old"], inputs["current"])
                    self.assertTrue(proof["functions"][0]["counterexample_replayed"])
                self.assertEqual({p.name: p.read_bytes() for p in self.out.iterdir()}, before)

    @unittest.skipIf(MISSING, "missing " + ", ".join(MISSING))
    def test_web_runtime_integer_operations(self):
        self.source.write_text("""fn quotient(x:i64,y:i64)->i64 {x/y}
fn remainder(x:i64,y:i64)->i64 {x%y}
fn flip(x:i8)->i8 {-x}
fn widen(x:i8)->i16 {convert<i16>(x)+1}
fn narrow(x:i64)->u32 {convert<u32>(x)}
fn product(x:u64,y:u64)->u64 {x*y}
""")
        built = run(self.tool, "runtime", self.source, "--emit", "module", "--out", self.out, check=True)
        self.assertEqual(json.loads(built.stdout)["evidence_kind"], "runtime-checks-only")
        run("node", "--input-type=module", "-e", """
            import assert from 'node:assert/strict';
            import {quotient, remainder, flip, widen, narrow, product} from './program.mjs';
            const min = -9223372036854775808n;
            assert.equal(quotient(-7n, 3n), -2n);
            assert.equal(remainder(-7n, 3n), -1n);
            assert.equal(remainder(min, -1n), 0n);
            assert.equal(widen(127), 128);
            assert.equal(narrow(4294967295n), 4294967295);
            assert.equal(product(4294967295n, 4294967297n), 18446744073709551615n);
            for (const bad of [() => quotient(min, -1n), () => quotient(1n, 0n),
                               () => remainder(1n, 0n), () => flip(-128),
                               () => narrow(-1n), () => narrow(4294967296n),
                               () => product(4294967296n, 4294967296n),
                               () => widen(0n), () => flip(1.5), () => product(1n)])
                assert.throws(bad, RangeError);
        """, cwd=self.out, check=True)

    def test_driver_web_integer_operations(self):
        self.trusted.write_text("fn flip(x:i8)->i8 {x}")
        self.source.write_text("fn flip(x:i8)->i8 {-x}")
        failed = self.build(("--target", "web", "--json"))
        self.assertEqual(failed.returncode, 1, failed)
        proof = json.loads(failed.stdout)["source_proof"]
        self.assertEqual(proof["status"], "failed")
        diagnostic, = proof["diagnostics"]
        self.assertEqual(diagnostic["counterexample"], {"x": "-128"})
        self.assertFalse(self.out.exists())

        reviewed = """fn flip(x:i8)->i8 requires x > -128; ensures result == -x; {-x}
fn zero()->i8 {-0}
fn extend(x:u8)->i16 ensures result==convert<i16>(x+0); {convert<i16>(x)}
fn offset(x:uint32)->u64 {convert<u64>(x + 0) + 9007199254740992}
fn shift(x:i64)->i64 requires x < 9223372036854775807; ensures result==x+1; {x+1}
fn low(x:u64)->u32 requires x <= 4294967295; {convert<u32>(x)}
fn check()->bool {flip(0)==0}
"""
        self.trusted.write_text(reviewed)
        self.source.write_text(reviewed)
        built = self.build(("--target", "web", "--json"))
        self.assertEqual(built.returncode, 0, built)
        self.assertEqual(json.loads(built.stdout)["source_proof"]["status"], "passed")
        run("node", "--input-type=module", "-e", """
            import assert from 'node:assert/strict';
            import {flip, zero, extend, offset, shift, low, check} from './program.mjs';
            assert.equal(zero(), 0);
            assert.equal(check(), true);
            assert.equal(flip(-127), 127);
            assert.equal(extend(255), 255);
            assert.equal(offset(4294967295), 9007203549708287n);
            assert.equal(shift(-9223372036854775808n), -9223372036854775807n);
            assert.equal(shift(9007199254740992n), 9007199254740993n);
            assert.equal(low(4294967295n), 4294967295);
            for (const bad of [() => flip(-128), () => shift(9223372036854775807n),
                               () => low(4294967296n), () => offset(1n), () => shift(1),
                               () => shift(), () => shift(0n, 1n)]) assert.throws(bad);
        """, cwd=self.out, check=True)

    def check_web_rejection(self, source, expression, message):
        self.out = Path(tempfile.mkdtemp(dir=self.work)) / "app"
        self.trusted.write_text(source)
        self.source.write_text(source)
        start = source.index(expression)
        end = start + len(expression)
        failed = self.build(("--target", "web", "--json"))
        self.assertEqual(failed.returncode, 2, failed)
        self.assertFalse(self.out.exists())
        report = json.loads(failed.stdout)
        self.assertEqual(report["source_proof"]["status"], "passed", report)
        diagnostic, = report["diagnostics"]
        self.assertEqual(diagnostic["message"], message)
        self.assertEqual((diagnostic["start"], diagnostic["end"], diagnostic["expression"]),
                         (start, end, expression))
        human = self.build(("--target", "web"))
        self.assertEqual(human.returncode, 2, human)
        self.assertIn(f"{message} at bytes {start}..{end}: {expression}", human.stderr)
        self.assertFalse(self.out.exists())

    def test_driver_web_integer_tagged_signatures(self):
        source = """fn first(x:i8,y:Option<u8>)->i8 {x}
fn second(y:Result<u8,bool>,x:u32)->u32 {x}
fn empty(x:i8)->Option<u8> {None}
"""
        self.trusted.write_text(source)
        self.source.write_text(source)
        self.build(("--target", "web"), check=True)
        run("node", "--input-type=module", "-e", """
            import assert from 'node:assert/strict';
            import {first, second, empty} from './program.mjs';
            assert.equal(first(-128, [1, 255]), -128);
            assert.equal(second([1, true], 4294967295), 4294967295);
            assert.deepEqual(empty(-1), [0, 0n]);
            assert.throws(() => first(0, [1, 256]), RangeError);
        """, cwd=self.out, check=True)

    def test_driver_web_float_diagnostic(self):
        self.check_web_rejection("fn echo(x:f32)->f32 {x}", "f32",
                                 "use the native C backend for f32 or f64")

    def test_driver_web_integer_result_equality(self):
        for ty, clauses in (
            ("i8", "ensures result==result;"),
            ("u32", "ensures x==result; ensures result==result;"),
            ("i8", "requires x==y; ensures result==result; ensures result==y;"),
        ):
            with self.subTest(clauses=clauses):
                source = f"fn f(x:{ty},y:{ty})->{ty} {clauses} {{x}}"
                self.out = Path(tempfile.mkdtemp(dir=self.work)) / "app"
                self.trusted.write_text(source)
                self.source.write_text(source)
                self.build(("--target", "web"), check=True)
                run("node", "--input-type=module", "-e", """
                    import assert from 'node:assert/strict';
                    import {f} from './program.mjs';
                    assert.equal(f(127, 127), 127);
                """, cwd=self.out, check=True)

    def test_driver_web_unsupported_interfaces(self):
        for ty, expression in (("Option<i32>", "i32"), ("Option<u32>", "u32"), ("Option<u16>", "u16"),
                               ("Result<u8,uint16>", "uint16"), ("string", None)):
            with self.subTest(ty=ty):
                reviewed = f"fn echo(x:{ty})->{ty} {{x}}"
                self.trusted.write_text(reviewed)
                self.source.write_text(reviewed)
                failed = run(self.tool, "build", self.source,
                             "--baseline", self.trusted, "--target", "web", "--out", self.out,
                             "--json", cwd=self.work)
                self.assertEqual(failed.returncode, 2, failed)
                report = json.loads(failed.stdout)
                if expression:
                    self.assertEqual(report["source_proof"]["status"], "failed")
                    diagnostic, = report["source_proof"]["diagnostics"]
                    self.assertEqual(diagnostic["expression"], expression)
                else:
                    self.assertEqual(report["source_proof"]["status"], "passed")
                    self.assertIn("unsupported web interface", report["error"])
                    self.assertEqual(report["startup"], "not-run")
                self.assertFalse(self.out.exists())

    def test_driver_web_required_checks(self):
        reviewed = "fn echo(x:u8)->u8 ensures result==x; {x} test zero {echo(0)==0}"
        self.trusted.write_text(reviewed)
        args = (self.tool, "build", self.source, "--baseline",
                self.trusted, "--target", "web", "--out", self.out, "--json")
        self.source.write_text(reviewed.replace("{x}", "{0}"))
        failed = run(*args, cwd=self.work)
        self.assertEqual(failed.returncode, 1, failed)
        self.assertEqual(json.loads(failed.stdout)["source_proof"]["status"], "failed")
        self.assertFalse(self.out.exists())
        self.source.write_text(reviewed)
        for flags in (("--emit", "exe"), ("--emit", "object"), ("--backend", "c"),
                      ("--backend", "direct"), ("--require-translation-validation",)):
            self.assertEqual(run(*args, *flags, cwd=self.work).returncode, 2)
            self.assertFalse(self.out.exists())
        env = {"PATH": str(self.work), "GILT_Z3": shutil.which("z3")}
        node = self.work / "node"
        for state, message, startup in (
            ("missing", "missing Node.js", "not-run"),
            ("non-executable", "cannot start Node.js", "not-run"),
            ("failing", "web startup failed", "failed"),
        ):
            if state == "non-executable":
                node.touch()
            if state == "failing":
                write_exit_tool(node, 1)
            failed = run(*args, "--emit", "module", cwd=self.work, env=env)
            self.assertEqual(failed.returncode, 2, failed)
            report = json.loads(failed.stdout)
            self.assertEqual(report["source_proof"]["status"], "passed")
            self.assertIn(message, report["error"])
            self.assertEqual(report["startup"], startup)
            self.assertEqual(report["execution"], "not-run")
            self.assertNotIn("artifacts", report)
            self.assertFalse(self.out.exists())
            node.unlink(missing_ok=True)
        node.symlink_to(shutil.which("node"))
        built = run(*args[:-1], "--emit", "module", cwd=self.work, env=env, check=True)
        self.assertIn("backend: javascript", built.stdout)
        self.assertIn("startup: passed", built.stdout)
        before = {p.name: p.read_bytes() for p in self.out.iterdir()}
        node.unlink()
        self.assertEqual(run(*args, cwd=self.work, env=env).returncode, 2)
        self.assertEqual({p.name: p.read_bytes() for p in self.out.iterdir()}, before)

    def test_driver_web_replay(self):
        _, baseline, producer, _, proof = self.boolean_certificate()
        certificate = self.work / "proof.json"
        args = (self.tool, "build", self.source, "--baseline",
                baseline, "--target", "web", "--require-replay", certificate,
                "--out", self.out, "--json")
        node = self.work / "node"
        node.write_text('#!/bin/sh\n: > started\nexec "$REAL_NODE" "$@"\n')
        node.chmod(0o755)
        started = self.work / "started"
        env = dict(os.environ, GILT_REPLAY_PRODUCER_SHA256=producer,
                   PATH=f"{self.work}:{os.environ['PATH']}", REAL_NODE=shutil.which("node"))
        invalid = json.dumps(proof | {"steps": ["1", "1", ""]})
        certificate.write_text(invalid)
        failed = run(*args, cwd=self.work, env=env)
        self.assertNotEqual(failed.returncode, 0)
        self.assertEqual(json.loads(failed.stdout)["certificate_replay"], "failed")
        self.assertFalse(started.exists())
        self.assertFalse(self.out.exists())
        certificate.write_text(json.dumps(proof))
        built = run(*args, cwd=self.work, env=env, check=True)
        artifact, = json.loads(built.stdout)["artifacts"]
        self.assertEqual((artifact["certificate_replay"], artifact["startup"]), ("passed", "passed"))
        started.unlink()
        before = {p.name: p.read_bytes() for p in self.out.iterdir()}
        certificate.write_text(invalid)
        failed = run(*args, cwd=self.work, env=env)
        self.assertEqual(failed.returncode, 1, failed)
        report = json.loads(failed.stdout)
        self.assertEqual(report["certificate_replay"], "failed")
        self.assertEqual(report["startup"], "not-run")
        self.assertFalse(started.exists())
        self.assertEqual({p.name: p.read_bytes() for p in self.out.iterdir()}, before)

    @unittest.skipIf(MISSING, "missing " + ", ".join(MISSING))
    def test_driver_project_wasm(self):
        tool = self.tool
        entry, _ = self.init_answer_project(tool)
        built = run(tool, "build", "--source", "src/answer.gilt", "--target", "wasm",
                    "--out", self.out, "--json", cwd=entry.parent, check=True)
        self.assertEqual(json.loads(built.stdout)["verification"]["exit"], 0)
        run("node", "--input-type=module", "-e", """
            import {readFileSync} from 'node:fs';
            const {instance} = await WebAssembly.instantiate(readFileSync('program.wasm'));
            if (instance.exports.answer(255) !== 255) process.exit(1);
        """, cwd=self.out, check=True)

    def test_driver_project_web(self):
        tool = self.tool
        entry, _ = self.init_answer_project(tool)
        built = run(tool, "build", "--source", "src/answer.gilt", "--target", "web",
                    "--out", self.out, "--json", cwd=entry.parent, check=True)
        self.assertEqual(json.loads(built.stdout)["verification"]["exit"], 0)
        run("node", "--input-type=module", "-e",
            "import {answer} from './program.mjs'; if(answer(255)!==255) process.exit(1)",
            cwd=self.out, check=True)

    def test_native_driver_requires_fresh_replay(self):
        source, baseline, producer, obligation, proof = self.boolean_certificate()
        certificate = self.work / "proof.json"
        certificate.write_text(json.dumps(proof))
        args = (self.tool, "build", self.source, "--baseline",
                baseline, "--require-replay", certificate, "--out", self.out, "--json")
        env = dict(self.refusal_env(), GILT_REPLAY_PRODUCER_SHA256=producer)
        result = run(*args, env=env, check=True)
        report = json.loads(result.stdout)
        self.assertEqual(report["certificate_replay"], "passed")
        self.assertEqual(report["artifacts"][0]["certificate_replay"], "passed")
        self.assertEqual(report["replay"]["function"], "flip")
        for key in ("source_sha256", "baseline_sha256"):
            self.assertEqual(report[key], obligation[key])
            self.assertEqual(report["replay"][key], obligation[key])
        self.assertEqual(report["replay"]["certificate_sha256"],
                         hashlib.sha256(certificate.read_bytes()).hexdigest())
        self.assertEqual(run(self.out / "program", input="0 1\n", check=True).stdout, "0\n")
        self.out.rename(self.work / "previous")
        for field in ("source_sha256", "baseline_sha256", "producer_sha256", "function"):
            changed = proof | {"obligation": obligation | {field: "cd" * 32}}
            certificate.write_text(json.dumps(changed))
            result = run(*args, env=env)
            self.assertNotEqual(result.returncode, 0)
            failure = json.loads(result.stdout)
            self.assertEqual(failure["source_proof"]["status"], "passed")
            self.assertEqual(failure["certificate_replay"], "failed")
            self.assertIn(field, failure["error"])
            self.assertFalse(self.out.exists())
        certificate.write_text(json.dumps(proof | {"steps": ["1", "1", ""]}))
        altered = run(*args, env=env)
        self.assertIn("proof steps", json.loads(altered.stdout)["error"])
        self.assertFalse(self.out.exists())
        certificate.write_text(json.dumps(proof))
        self.source.write_text(source + "\n")
        stale = run(*args, env=env)
        self.assertIn("source_sha256", json.loads(stale.stdout)["error"])
        self.assertFalse(self.out.exists())
        self.source.write_text(source)
        for options in (("--replay-timeout-ms", "60001"), ("--require-translation-validation",),
                         ("--backend", "unknown"), ("--target", "web", "--emit", "exe")):
            self.assertEqual(run(*args, *options, env=env).returncode, 2)
            self.assertFalse(self.out.exists())
        for budget in ("0", "1"):
            result = run(*args, "--replay-timeout-ms", budget, env=env)
            self.assertEqual(result.returncode, 1, result)
            report = json.loads(result.stdout)
            self.assertIn("timed out", report["error"])
            self.assertEqual(report["status"], "incomplete")
            self.assertEqual(report["replay"]["status"], "incomplete")
            self.assertEqual(report["replay"]["code"], "proof-incomplete")
            self.assertEqual(report["certificate_replay"], "failed")
            self.assertFalse(self.out.exists())
        if platform.machine() == "x86_64":
            direct = (*args, "--backend", "direct")
            certificate.write_text(json.dumps(proof | {"steps": ["1", "1", ""]}))
            failed = run(*direct, env=env)
            self.assertEqual(json.loads(failed.stdout)["certificate_replay"], "failed")
            self.assertFalse(self.out.exists())
            certificate.write_text(json.dumps(proof))
            built = run(*direct, env=env, check=True)
            artifact, = json.loads(built.stdout)["artifacts"]
            self.assertEqual((artifact["backend"], artifact["certificate_replay"]), ("direct", "passed"))
            self.assertEqual(run(self.out / "program", input="0 1\n", check=True).stdout, "0\n")
            self.out.rename(self.work / "direct")
        solver = self.work / "solver"
        solver.write_text('#!/bin/sh\nprintf "changed" > input.gilt\nprintf "{}" > trusted.json\n'
                          'exec "$Z3" "$@"\n')
        solver.chmod(0o700)
        env.update(GILT_Z3=str(solver), Z3=shutil.which("z3"))
        result = run(*args[:-1], cwd=self.work, env=env, check=True)
        self.assertIn("certificate replay: passed", result.stdout)
        self.assertEqual(self.source.read_text(), "changed")
        self.assertEqual(baseline.read_text(), "{}")
        self.assertEqual(run(self.out / "program", input="0 1\n", check=True).stdout, "0\n")

    def test_offline_boolean_replay(self):
        source, baseline, producer, obligation, proof = self.boolean_certificate()
        certificate = self.work / "proof.json"
        tools = self.work / "tools"
        tools.mkdir()
        for name in ("dirname", "sha256sum"):
            (tools / name).symlink_to(shutil.which(name))
        env = {"PATH": str(tools), "GILT_REPLAY_PRODUCER_SHA256": producer}
        direct = self.work / "direct"
        run(self.tool, "rebuild", direct, "--backend", "direct", cwd=self.work, check=True)
        check_stage(direct)
        for stage in (self.tool.parent, direct.rename(self.work / "relocated")):
            args = (stage / "gilt-driver", "obligation", self.source, "--function", "flip",
                    "--baseline", baseline, "--replay", certificate)

            def replay(text, status):
                certificate.write_text(text)
                result = run(*args, "--json", cwd=self.work, env=env)
                self.assertEqual((result.returncode, result.stderr), (status, ""), result)
                report = json.loads(result.stdout)
                for field in ("proof", "execution", "translation_validation"):
                    self.assertEqual(report[field], "not_run")
                self.assertEqual(report["certificate_replay"], "failed" if status else "passed")
                return report

            report = replay(json.dumps(proof), 0)
            self.assertEqual(report["status"], "replayed")
            self.assertEqual(report["compiler_sha256"], producer)
            self.assertEqual(report["limits"], {"parameters": 12,
                                                "violation_bytes_times_cases": 8388608,
                                                "certificate_bytes": 4194304})
            for key in ("function", "source_sha256", "baseline_sha256"):
                self.assertEqual(report[key], obligation[key])
            self.assertEqual(report["certificate_sha256"],
                             hashlib.sha256(certificate.read_bytes()).hexdigest())
            self.assertEqual(run(*args, cwd=self.work, env=env, check=True).stdout,
                             "flip: Boolean certificate replayed (boolean-split-v1)\n")
            replay(json.dumps(proof, sort_keys=True), 0)
            samples = stage / "samples"
            original = samples.rename(stage / "samples.real")
            try:
                for field, term, fault, witness, reason in (
                    ("violation", "(= v8 v12)", "(= v8 v10)", True, "obligation failed"),
                    ("violation", "(not v2)", "(not v3)", True, "obligation failed"),
                    ("admission", "(and v2 v3)", "(and v2 false)", True, "witness"),
                    ("admission", "(and v2 v3)", "(and v2 true)", False, "witness"),
                ):
                    samples.write_text(
                        f'#!/bin/sh\n"{original}" "$@" | {shutil.which("sed")} '
                        f"'s/{term}/{fault}/g'\n")
                    samples.chmod(0o755)
                    faulty = obligation | {field: obligation[field].replace(term, fault)}
                    changed = proof | {"obligation": faulty, "witness": [witness]}
                    self.assertIn(reason, replay(json.dumps(changed), 1)["error"])
            finally:
                original.replace(samples)
            for change, reason in (
                ({"steps": ["1", "1", ""]}, "proof steps"),
                ({"steps": ["0", "1"]}, "proof steps"),
                ({"steps": ["0", "1", "", ""]}, "proof steps"),
                ({"witness": [False]}, "witness"),
                ({"obligation": dict(obligation, admission="false")}, "admission"),
                ({"obligation": dict(obligation, violation="false")}, "violation"),
                ({"obligation": dict(obligation, producer_sha256="00" * 32)}, "producer"),
            ):
                self.assertIn(reason, replay(json.dumps(proof | change), 1)["error"])
            self.assertIn("incomplete", replay(json.dumps(proof)[:-1], 1)["error"])
            self.assertIn("byte limit", replay(json.dumps(proof).ljust(4194305), 1)["error"])
            self.assertIn("invalid", replay(json.dumps(proof).replace("true]", "tr\nue]"), 1)["error"])
            env.pop("GILT_REPLAY_PRODUCER_SHA256")
            self.assertIn("GILT_REPLAY_PRODUCER_SHA256", replay(json.dumps(proof), 1)["error"])
            env["GILT_REPLAY_PRODUCER_SHA256"] = producer
            self.source.write_text(source + "\n")
            self.assertIn("source_sha256", replay(json.dumps(proof), 1)["error"])
            self.source.write_text(source.replace("{ !x }", "{ x }"))
            self.assertIn("source_sha256", replay(json.dumps(proof), 1)["error"])
            self.source.write_text(source.replace("{ !x }", "{ 1 == 2 }"))
            self.assertIn("unsupported", replay(json.dumps(proof), 1)["error"])
            self.source.write_text(source)
            reviewed = baseline.read_text()
            baseline.write_text(reviewed + "\n")
            self.assertIn("baseline_sha256", replay(json.dumps(proof), 1)["error"])
            baseline.write_text(reviewed.replace("!(x)", "x"))
            self.assertIn("contract changed", replay(json.dumps(proof), 1)["error"])
            baseline.write_text(reviewed)
            replay(json.dumps(proof, indent=2), 0)
            contracts = json.loads(reviewed)
            contracts["functions"]["flip"]["parameters"].append(["y", "bool"])
            baseline.write_text(json.dumps(contracts))
            self.source.write_text(source.replace("x: bool", "x: bool, y: bool"))
            pair = obligation | {
                "source_sha256": hashlib.sha256(self.source.read_bytes()).hexdigest(),
                "baseline_sha256": hashlib.sha256(baseline.read_bytes()).hexdigest(),
            }
            for query in ("admission", "violation"):
                pair[query] = obligation[query].replace(
                    "(define-fun v0", "(declare-const p1 Bool)\n(define-fun v0"
                ).replace("(assert true)", "(assert (and true true))")
            split = proof | {"obligation": pair, "witness": [True, False],
                             "steps": ["00", "01", "0", "10", "11", "1", ""]}
            replay(json.dumps(split), 0)
            self.assertIn("witness", replay(json.dumps(split | {"witness": [False, True]}), 1)["error"])
            for condition in ("true", "false"):
                self.source.write_text(source.replace("requires x", f"requires {condition}"))
                baseline.write_text(reviewed.replace('["x"]', f'["{condition}"]'))
                bound = obligation | {
                    "source_sha256": hashlib.sha256(self.source.read_bytes()).hexdigest(),
                    "baseline_sha256": hashlib.sha256(baseline.read_bytes()).hexdigest(),
                }
                for query in ("admission", "violation"):
                    bound[query] = obligation[query].replace("Bool p0)", f"Bool {condition})", 1)
                for witness in ([True], [False]):
                    alternate = proof | {"obligation": bound, "witness": witness}
                    result = replay(json.dumps(alternate, sort_keys=True), int(condition == "false"))
                    if condition == "false":
                        self.assertIn("witness", result["error"])
            contracts = json.loads(reviewed)
            contracts["functions"]["invert"] = {
                "parameters": [["x", "bool"]], "returns": "bool", "requires": [], "ensures": []}
            baseline.write_text(json.dumps(contracts))
            self.source.write_text("fn invert(x: bool) -> bool { !x }\n"
                                   + source.replace("{ !x }", "{ invert(x) }"))
            self.assertIn("unsupported", replay(json.dumps(proof), 1)["error"])
            for count, reason in ((13, "unsupported"), (12, "query work limit")):
                contracts = json.loads(reviewed)
                params = contracts["functions"]["flip"]["parameters"]
                params.extend([f"y{i}", "bool"] for i in range(count-1))
                signature = ", ".join(f"{key}: {ty}" for key, ty in params)
                baseline.write_text(json.dumps(contracts))
                self.source.write_text(source.replace("x: bool", signature)
                                       .replace("{ !x }", "{ " + "!" * 51 + "x }"))
                self.assertIn(reason, replay(json.dumps(proof), 1)["error"])
            baseline.write_text(reviewed)
            self.source.write_text(source)

    def test_exhaustive_file_boundary(self):
        source = ("fn identity(x:u8)->u8 ensures result == x; { BODY }\n"
                  "test typical { identity(7) == 7 }\n")
        self.source.write_text(source.replace("BODY", "if x == 255 { 0 } else { x }"))
        self.assertEqual(run(self.tool, "samples", self.source, check=True).stdout,
                         "examples passed: 1\n")
        failed = run(self.tool, "check", self.source, "--json", cwd=self.work)
        self.assertEqual((failed.returncode, failed.stderr), (1, ""))
        report = json.loads(failed.stdout)
        self.assertEqual(report["diagnostics"][0]["counterexample"], {"x": 255})
        self.assertEqual(report["diagnostics"][0]["code"], "postcondition")
        self.assertEqual(report["functions"], [{"name": "identity", "status": "failed",
                                               "total_inputs": 256, "admitted_inputs": 256}])
        self.source.write_text(source.replace("BODY", "x"))
        repaired = run(self.tool, "check", self.source, cwd=self.work, check=True)
        self.assertEqual(repaired.stdout, "identity: verified (256 admitted inputs / 256 total)\n"
                         "passed; 0 tests passed\n")

    def test_exhaustive_file_tests(self):
        source = ("fn identity(x:u8)->u8 ensures result == x; { BODY }\n"
                  "test typical { identity(7) == 7 }\n")
        for env in (None, {"PATH": ""}):
            tool = self.tool
            path = self.source
            path.write_text(source.replace("BODY", "if x == 255 { 0 } else { x }"))
            failed = run(tool, "test", path, "--json", cwd=self.work, env=env)
            self.assertEqual((failed.returncode, failed.stderr), (1, ""))
            report = json.loads(failed.stdout)
            self.assertEqual(report["evidence_kind"], "exhaustive-verification")
            self.assertEqual((report["status"], report["tests_passed"]), ("failed", 1))
            self.assertEqual(report["functions"], [{"name": "identity", "status": "failed",
                                                    "total_inputs": 256, "admitted_inputs": 256}])
            diagnostic, = report["diagnostics"]
            start = source.index("result")
            self.assertEqual((diagnostic["start"], diagnostic["end"], diagnostic["counterexample"]),
                             (start, start + len("result == x"), {"x": 255}))
            text = run(tool, "test", path, cwd=self.work, env=env)
            self.assertEqual(text.returncode, 1)
            self.assertIn('  counterexample: {"x":255}\n', text.stdout)
            self.assertIn(f" --> {path}:1:{start+1}\n", text.stdout)
            self.assertIn(f"  | {' '*start}^^^^^^^^^^^\n", text.stdout)
            self.assertTrue(text.stdout.endswith("failed; 1 tests passed\n"))
            path.write_text(source.replace("BODY", "x"))
            repaired = run(tool, "test", path, cwd=self.work, env=env, check=True)
            self.assertEqual(repaired.stdout, "identity: verified (256 admitted inputs / 256 total)\n"
                             "passed; 1 tests passed\n")

    def test_exhaustive_invalid_file(self):
        for expression, code, message in [
                ("", "syntax", "expected expression"),
                ("1", "type", "expected `bool`, found `int`")]:
            with self.subTest(expression=expression):
                source = f"test bad {{ {expression}}}"
                self.source.write_text(source)
                command = (self.tool, "test", self.source.name)
                result = run(*command, "--json", cwd=self.work)
                self.assertEqual((result.returncode, result.stderr), (1, ""))
                self.assertEqual(json.loads(result.stdout), {
                    "schema_version": 1, "evidence_kind": "exhaustive-verification",
                    "status": "failed", "functions": [], "tests_passed": 0,
                    "diagnostics": [{"code": code, "message": message, "start": 11, "end": 12}]})
                text = run(*command, cwd=self.work)
                self.assertEqual((text.returncode, text.stderr), (1, ""))
                self.assertEqual(text.stdout, f"error[{code}]: {message}\n --> {self.source.name}:1:12\n"
                                 f"1 | {source}\n  |            ^\nfailed; 0 tests passed\n")
                stream = run(self.tool, "test", self.source.name, "--jsonl", cwd=self.work)
                self.assertEqual((stream.returncode, stream.stderr), (1, ""))
                events = list(map(json.loads, stream.stdout.splitlines()))
                self.assertEqual(events[0]["result"]["diagnostic"], {
                    "code": code, "message": message, "start": 11, "end": 12, "counterexample": None})
                self.assertEqual(events[-1]["exit"], 1)

    def test_exhaustive_file_error_spans(self):
        for source, code, message, start, end in [
                ("test bad { true", "syntax", "expected `}`", 15, 15),
                ("test bad { @ }", "syntax", "unexpected character", 11, 12),
                ("test bad { missing }", "name", "unknown variable `missing`", 11, 18),
                ("test bad { true + 1 == 0 }", "type",
                 "incompatible expression types (no implicit integer-width conversions)", 11, 19)]:
            with self.subTest(source=source):
                self.source.write_text(source)
                result = run(self.tool, "test", self.source, "--json", cwd=self.work)
                self.assertEqual((result.returncode, result.stderr), (1, ""))
                self.assertEqual(json.loads(result.stdout)["diagnostics"], [
                    {"code": code, "message": message, "start": start, "end": end}])
        self.source.write_text("test valid { true }")
        limited = run(self.tool, "test", self.source, "--json", cwd=self.work,
                      env=dict(os.environ, GILT_TOKEN_BYTES="1"))
        self.assertEqual((limited.returncode, limited.stdout), (2, ""))
        self.assertIn("token storage exhausted", limited.stderr)

    def test_file_test_eof_stream(self):
        path = self.source
        for source, offset, line, column in [
                ("test bad { true", 15, 1, 16),
                ("test bad { true\n", 16, 2, 1),
                ("// note\ntest bad { true", 23, 2, 16)]:
            path.write_text(source)
            for args in [(), ("--filter", "bad")]:
                with self.subTest(path=path, source=source, tool=self.tool, args=args):
                    stream = run(self.tool, "test", path.name, *args, "--jsonl", cwd=self.work)
                    self.assertEqual((stream.returncode, stream.stderr), (1, ""))
                    events = list(map(json.loads, stream.stdout.splitlines()))
                    self.assertEqual(events[-1]["exit"], 1)
                    error = events[0]["result"]
                    self.assertEqual(error["diagnostic"], {
                        "code": "syntax", "message": "expected `}`", "start": offset,
                        "end": offset, "counterexample": None})
                    self.assertEqual((error["line"], error["column"]), (line, column))

    def test_exhaustive_runtime_evidence(self):
        source = ("fn flip(x:bool)->bool ensures result == x; {if x {false} else {true}}\n"
                  "test branch { flip(true) }\ntest overflow { 255 + 1 == 0 }\n")
        self.source.write_text(source)
        addition = source.index("255")
        arithmetic = {"code": "arithmetic", "start": addition, "end": addition + 7,
                      "message": "this expression evaluates to 256, but `u8` can only hold values from 0 to 255"}
        guard = source.index("x {false")
        branch = {"condition": True, "guard": {"start": guard, "end": guard + 1},
                  "selected": {"start": guard + 3, "end": guard + 8}, "result": False}
        for env in (None, {"PATH": ""}):
            tool = self.tool
            command = (tool, "test", self.source.name)
            for args in [(), ("--filter", "overflow")]:
                with self.subTest(tool=tool, args=args):
                    stream = run(*command, *args, "--jsonl", cwd=self.work, env=env)
                    self.assertEqual((stream.returncode, stream.stderr), (1, ""))
                    events = list(map(json.loads, stream.stdout.splitlines()))
                    errors = [e["result"] for e in events if e["event"] == "diagnostic"]
                    self.assertEqual(errors[-1]["diagnostic"], dict(arithmetic, counterexample=None))
                    self.assertEqual((errors[-1]["line"], errors[-1]["column"]), (3, 17))
                    self.assertEqual(events[-1]["exit"], 1)
                    self.assertEqual(events[-2]["result"]["selected"], 1 if args else 2)
                    if not args:
                        self.assertEqual(errors[0]["diagnostic"]["branch"], branch)
            failed = run(*command, "--json", cwd=self.work, env=env)
            self.assertEqual(json.loads(failed.stdout)["diagnostics"][1]["branch"], branch)
            for args in [(), ("--filter", "branch")]:
                text = run(*command, *args, cwd=self.work, env=env)
                self.assertIn(f"1 | {source.splitlines()[0]}\n  | {' ' * source.index('result')}^^^^^^^^^^^", text.stdout)
                self.assertIn(f"guard {guard}..{guard+1} was true; branch {guard+3}..{guard+8} returned false", text.stdout)

    def test_file_test_u64_arithmetic(self):
        for expression, argument, value in [
                ("x - 1", 0, -1),
                ("x + 1", MAX, 18446744073709551616),
                ("x * x", MAX, 340282366920938463426481119284349108225)]:
            source = f"fn dec(x:u64)->u64 {{ {expression} }} test bad {{ dec({argument}) == 0 }}"
            message = (f"this expression evaluates to {value}, but `u64` can only hold values "
                       "from 0 to 18446744073709551615")
            diagnostic = {"code": "arithmetic", "message": message,
                          "start": 21, "end": 26, "counterexample": None}
            path = self.source
            path.write_text(source)
            for args in [(), ("--filter", "bad")]:
                with self.subTest(expression=expression, path=path, tool=self.tool, args=args):
                    command = (self.tool, "test", path.name, *args)
                    result = run(*command, "--json", cwd=self.work)
                    self.assertEqual((result.returncode, result.stderr), (1, ""))
                    report = json.loads(result.stdout)
                    expected = message if args else f"test `bad`: {message}"
                    if args:
                        self.assertEqual(report["results"][0]["diagnostic"], diagnostic)
                    else:
                        limit, failure = report["diagnostics"]
                        self.assertEqual(limit["code"], "verification-limit")
                        self.assertEqual(failure, {
                            "code": "arithmetic", "message": expected, "start": 21, "end": 26})
                    stream = run(*command, "--jsonl", cwd=self.work)
                    self.assertEqual((stream.returncode, stream.stderr), (1, ""))
                    events = list(map(json.loads, stream.stdout.splitlines()))
                    self.assertEqual(events[0]["result"]["diagnostic"], diagnostic)
                    self.assertEqual(events[-1]["exit"], 1)
                    text = run(*command, cwd=self.work)
                    self.assertEqual((text.returncode, text.stderr), (1, ""))
                    self.assertIn(f"error[arithmetic]: {expected}\n --> {path.name}:1:22\n"
                                  f"1 | {source}\n  | {' ' * 21}^^^^^", text.stdout)

    def test_exhaustive_named_failures(self):
        source = ("fn positive(x:u8)->bool requires x>0; {true}\n"
                  "test excluded { positive(0) }\n"
                  "test wrong { false }\n"
                  "test overflow { 255 + 1 == 0 }\n"
                  "test valid { positive(1) }\n")
        self.source.write_text(source)
        for env in (None, {"PATH": ""}):
            tool = self.tool
            failed = run(tool, "test", self.source, "--json", cwd=self.work, env=env)
            self.assertEqual((failed.returncode, failed.stderr), (1, ""))
            report = json.loads(failed.stdout)
            self.assertEqual(report["functions"], [{"name": "positive", "status": "verified",
                                                    "admitted_inputs": 255, "total_inputs": 256}])
            self.assertEqual(report["tests_passed"], 1)
            self.assertEqual(report["diagnostics"], [
                {"code": code, "message": message, "start": source.index(expr),
                 "end": source.index(expr) + len(expr)}
                for expr, code, message in [
                    ("positive(0)", "precondition", "test `excluded`: call to `positive` violates its precondition"),
                    ("false", "test-failed", "test `wrong` failed"),
                    ("255 + 1", "arithmetic", "test `overflow`: this expression evaluates to 256, but `u8` can only hold values from 0 to 255"),
                ]])

    def test_exhaustive_file_selection(self):
        source = ("fn wide(x:u64)->u64 {x}\n"
                  "test typical { wide(7) == 7 }\n"
                  "test wrong { false }\n")
        for env in (None, {"PATH": ""}):
            tool = self.tool
            path = self.source
            path.write_text(source)
            command = (tool, "test", path.name)
            whole = run(*command, "--json", cwd=self.work, env=env)
            self.assertEqual((whole.returncode, whole.stderr), (1, ""))
            report = json.loads(whole.stdout)
            self.assertEqual(report["functions"], [{"name": "wide", "status": "inconclusive",
                                                    "admitted_inputs": 0, "total_inputs": MAX}])
            self.assertEqual([d["code"] for d in report["diagnostics"]],
                             ["verification-limit", "test-failed"])
            selected = run(*command, "--filter", "typical", "--json", cwd=self.work, env=env, check=True)
            self.assertEqual(json.loads(selected.stdout)["results"], [
                {"phase": "test", "id": f"{path.name}::typical", "status": "passed"},
                {"phase": "selection", "id": "test", "status": "counted", "selected": 1,
                 "filtered": 1, "detail": "1 selected, 1 filtered out"}])
            args = ("--exact", f"{path.name}::wrong")
            text = run(*command, *args, cwd=self.work, env=env)
            self.assertEqual(text.returncode, 1)
            self.assertIn(f" --> {path.name}:3:14", text.stdout)
            self.assertIn("1 selected, 1 filtered out", text.stdout)
            stream = run(*command, *args, "--jsonl", cwd=self.work, env=env)
            self.assertEqual((stream.returncode, stream.stderr), (1, ""))
            diagnostic, result, selection, summary = map(json.loads, stream.stdout.splitlines())
            self.assertEqual(diagnostic["event"], "diagnostic")
            error = diagnostic["result"]["diagnostic"]
            start = source.index("false")
            self.assertEqual((error["code"], error["start"], error["end"]),
                             ("test-failed", start, start + 5))
            self.assertEqual(result["result"]["id"], args[1])
            self.assertEqual(selection["result"]["detail"], "1 selected, 1 filtered out")
            self.assertEqual(summary, {"event": "summary", "command": "test", "exit": 1,
                                       "rerun": ["gilt", "test", path.name, *args, "--jsonl"],
                                       "schema_version": 2, "status": "failed"})
            path.write_text(source.replace("false", "true"))
            incomplete = run(*command, cwd=self.work, env=env)
            self.assertEqual(incomplete.returncode, 1)
            self.assertIn("wide: inconclusive", incomplete.stdout)
            self.assertTrue(incomplete.stdout.endswith("failed; 2 tests passed\n"))

    def test_exhaustive_byte_witnesses(self):
        driver = self.tool
        for start in range(0, 256, 32):
            values = range(start, start + 32)
            self.source.write_text("".join(
                f"fn except{i}(x:u8)->u8 ensures result!={i}; {{x}}\n" for i in values))
            failed = run(driver, "check", self.source, "--json", cwd=self.work, env={"PATH": ""})
            self.assertEqual((failed.returncode, failed.stderr), (1, ""))
            report = json.loads(failed.stdout)
            self.assertEqual([d["counterexample"] for d in report["diagnostics"]],
                             [{"x": i} for i in values])
            self.assertEqual([f["admitted_inputs"] for f in report["functions"]],
                             [i + 1 for i in values])

    def test_exhaustive_arithmetic(self):
        source = ("fn inc(x:u8)->u8 {x+1}\n"
                  "fn dec(y:u8)->u8 {y-1}\n"
                  "fn div(z:u8)->u8 {1/z}\n")
        self.source.write_text(source)
        failed = run(self.tool, "check", self.source, "--json", cwd=self.work)
        self.assertEqual((failed.returncode, failed.stderr), (1, ""))
        report = json.loads(failed.stdout)
        self.assertEqual([f["admitted_inputs"] for f in report["functions"]], [256, 1, 1])
        self.assertEqual(report["diagnostics"], [
            {"code": "arithmetic", "counterexample": witness,
             "start": source.index(expr), "end": source.index(expr) + len(expr), "message": message}
            for expr, witness, message in [
                ("x+1", {"x": 255}, "this expression evaluates to 256, but `u8` can only hold values from 0 to 255"),
                ("y-1", {"y": 0}, "this expression evaluates to -1, but `u8` can only hold values from 0 to 255"),
                ("1/z", {"z": 0}, "the divisor in `1 / 0` is zero"),
            ]])

    def test_exhaustive_signed_identity(self):
        driver = self.tool
        for start in range(-128, 128, 32):
            values = range(start, start + 32)
            self.source.write_text("fn identity(x:i8)->i8 ensures result==x; {x}\n" + "".join(
                f"fn except{i+128}(x:i8)->i8 ensures result!={i}; {{x}}\n" for i in values))
            result = run(driver, "check", self.source, "--json", cwd=self.work, env={"PATH": ""})
            self.assertEqual((result.returncode, result.stderr), (1, ""))
            report = json.loads(result.stdout)
            self.assertEqual(report["functions"][0], {"name": "identity", "status": "verified",
                                                     "admitted_inputs": 256, "total_inputs": 256})
            self.assertEqual([row["counterexample"] for row in report["diagnostics"]],
                             [{"x": i} for i in values])

    def test_exhaustive_optional_bool_identity(self):
        with patch.object(sys, "path", [str(ROOT / "scripts"), *sys.path]):
            import installed_workflows
        self.check_tagged_identity(installed_workflows.optional_bool_cases())
        self.source.write_text("fn large(x:Option<bool>,y:u16)->u16 requires y==0; {y}\n")
        for tool in self.review_compilers():
            result = run(tool, "check", self.source, "--json", cwd=self.work)
            self.assertEqual(result.returncode, 1, result)
            report = json.loads(result.stdout)
            row, = report["functions"]
            self.assertEqual((row["status"], row["total_inputs"], row["admitted_inputs"]),
                             ("inconclusive", 196608, 0))
            issue, = report["diagnostics"]
            self.assertEqual(issue["code"], "verification-limit")

    def test_exhaustive_result_bool_identity(self):
        with patch.object(sys, "path", [str(ROOT / "scripts"), *sys.path]):
            import installed_workflows
        self.check_tagged_identity(installed_workflows.result_bool_cases())

    def test_exhaustive_composite_domains(self):
        for ty, total in (("Result<bool,u8>", 258), ("Result<u8,bool>", 258), ("Result<u8,u8>", 512),
                          ("Option<i8>", 257), ("Result<i8,u8>", 512), ("Result<u8,i8>", 512),
                          ("Result<i8,i8>", 512), ("Result<i8,bool>", 258), ("Result<bool,i8>", 258),
                          ("Option<Result<bool,i8>>", 259),
                          ("Result<Option<u8>,Option<bool>>", 260), ("Option<u16>", 65537),
                          ("Result<i16,u16>", 131072), ("Result<u32,bool>", 4294967298),
                          ("Result<bool,u64>", MAX), ("Result<i64,i8>", MAX)):
            self.source.write_text(f"fn keep(x:{ty})->{ty} {{x}}\n")
            for tool in self.review_compilers():
                with self.subTest(tool=tool, ty=ty):
                    result = run(tool, "check", self.source, "--json", cwd=self.work)
                    limited = total > 65536
                    self.assertEqual(result.returncode, int(limited), result)
                    report = json.loads(result.stdout)
                    row, = report["functions"]
                    self.assertEqual((row["status"], row["total_inputs"], row["admitted_inputs"]),
                                     ("inconclusive", total, 0) if limited else ("verified", total, total))
                    self.assertEqual([d["code"] for d in report["diagnostics"]],
                                     ["verification-limit"] if limited else [])
        self.source.write_text("fn keep(x:Result<i8,u8>)->Result<i8,u8> ensures result==x; {x}\n")
        for tool in self.review_compilers():
            invalid = run(tool, "check", self.source, cwd=self.work)
            self.assertNotEqual(invalid.returncode, 0, invalid)
            self.assertIn("use match to inspect a scalar Option or Result", invalid.stdout + invalid.stderr)

    def test_exhaustive_result_order(self):
        inputs = [("Ok", n) for n in range(-128, 128)] + [("Err", n) for n in range(256)]
        for start in range(0, 512, 16):
            batch = inputs[start:start+16]
            source = ""
            for index, (case, value) in enumerate(batch, start):
                other = "Err" if case == "Ok" else "Ok"
                source += (f"fn read{index}(x:Result<i8,u8>)->bool ensures result; "
                           f"{{match x {{{case}(n)=>n!={value},{other}(e)=>true}}}}\n")
            self.source.write_text(source)
            for tool in self.review_compilers():
                result = run(tool, "check", self.source, "--json", cwd=self.work)
                self.assertEqual(result.returncode, 1, result)
                report = json.loads(result.stdout)
                self.assertEqual([row["admitted_inputs"] for row in report["functions"]],
                                 list(range(start+1, start+17)))
                self.assertEqual([issue["counterexample"] for issue in report["diagnostics"]],
                                 [{"x": {"case": case, "payload": value}} for case, value in batch])
        for ty, expression, admitted, total, case, payload in (
                ("Result<u8,bool>", "match x {Ok(n)=>true,Err(b)=>!b}", 258, 258, "Err", True),
                ("Result<bool,u8>", "match x {Ok(b)=>true,Err(n)=>n!=0}", 3, 258, "Err", 0),
                ("Result<u8,u8>", "match x {Ok(n)=>true,Err(n)=>n!=255}", 512, 512, "Err", 255),
                ("Result<u8,i8>", "match x {Ok(n)=>true,Err(n)=>n!=-128}", 257, 512, "Err", -128),
                ("Option<Result<bool,i8>>", "match x {None=>true,Some(r)=>match r {Ok(b)=>true,Err(i)=>i!=127}}",
                 259, 259, "Some", {"case": "Err", "payload": 127})):
            self.source.write_text(f"fn read(x:{ty})->bool ensures result; {{{expression}}}\n")
            for tool in self.review_compilers():
                with self.subTest(tool=tool, ty=ty):
                    result = run(tool, "check", self.source, "--json", cwd=self.work)
                    self.assertEqual(result.returncode, 1, result)
                    report = json.loads(result.stdout)
                    row, = report["functions"]
                    self.assertEqual((row["status"], row["total_inputs"], row["admitted_inputs"]),
                                     ("failed", total, admitted))
                    issue, = report["diagnostics"]
                    self.assertEqual(issue["code"], "postcondition")
                    self.assertEqual(self.source.read_text()[issue["start"]:issue["end"]], "result")
                    self.assertEqual(json.dumps(issue["counterexample"], sort_keys=True),
                                     json.dumps({"x": {"case": case, "payload": payload}}, sort_keys=True))
        self.source.write_text("fn read(x:Result<i8,bool>,y:bool)->bool ensures result; "
                               "{match x {Ok(n)=>true,Err(b)=>b||y}}\n")
        for tool in self.review_compilers():
            stream = run(tool, "exhaustive", "input.gilt", "--jsonl", cwd=self.work)
            self.assertEqual(stream.returncode, 1, stream)
            *events, summary = map(json.loads, stream.stdout.splitlines())
            self.assertEqual(summary["exit"], 1)
            self.assertEqual(events[-1]["result"]["diagnostic"]["counterexample"],
                             {"x": {"case": "Err", "payload": False}, "y": False})
            row = next(event["result"] for event in events if event["result"]["phase"] == "exhaustive")
            self.assertEqual((row["total_inputs"], row["admitted_inputs"]), (516, 257))

    def test_exhaustive_result_limit(self):
        params = ",".join(f"x{i}:Result<bool,bool>" for i in range(8))
        self.source.write_text(f"fn edge({params})->bool {{true}}\n"
                               f"fn large({params},y:bool)->bool requires y; {{y}}\n")
        for tool in self.review_compilers():
            result = run(tool, "check", self.source, "--json", cwd=self.work)
            self.assertEqual(result.returncode, 1, result)
            report = json.loads(result.stdout)
            self.assertEqual([(r["status"], r["total_inputs"], r["admitted_inputs"]) for r in report["functions"]],
                             [("verified", 65536, 65536), ("inconclusive", 131072, 0)])
            issue, = report["diagnostics"]
            self.assertEqual(issue["code"], "verification-limit")

    def check_tagged_identity(self, cases):
        for step in cases:
            self.source.write_text(step.files["input.gilt"])
            for tool in self.review_compilers():
                with self.subTest(tool=tool, source=self.source.read_text()):
                    result = run(tool, "check", self.source, "--json", cwd=self.work)
                    self.assertEqual((result.returncode, result.stderr), (step.code, ""), result.stdout)
                    self.assertEqual(json.dumps(json.loads(result.stdout), sort_keys=True),
                                     json.dumps(step.stdout, sort_keys=True))
                    if step.code:
                        issue, = step.stdout["diagnostics"]
                        stream = run(tool, "exhaustive", "input.gilt", "--jsonl", cwd=self.work)
                        self.assertEqual(stream.returncode, 1, stream)
                        *events, summary = map(json.loads, stream.stdout.splitlines())
                        self.assertEqual(summary["exit"], 1)
                        self.assertEqual(json.dumps(events[-1]["result"]["diagnostic"], sort_keys=True),
                                         json.dumps(issue, sort_keys=True))

    def test_exhaustive_optional_byte_identity(self):
        with patch.object(sys, "path", [str(ROOT / "scripts"), *sys.path]):
            import installed_workflows
        for step in installed_workflows.optional_byte_cases():
            self.source.write_text(step.files["input.gilt"])
            result = run(self.tool, "check", self.source, "--json", cwd=self.work, env={"PATH": ""})
            self.assertEqual((result.returncode, result.stderr), (step.code, ""), result.stdout)
            self.assertEqual(json.loads(result.stdout), step.stdout)

    def test_exhaustive_incomplete(self):
        driver = self.tool
        self.source.write_text("fn f(x:u8)->u8 ensures result+1>x; {x}")
        result = run(driver, "check", self.source, cwd=self.work,
                     env={"PATH": "", "GILT_ARITHMETIC_WORDS": "1"})
        self.assertEqual((result.returncode, result.stdout), (2, ""))
        self.assertIn("exhaustive check incomplete", result.stderr)
        limited = run(driver, "check", self.source, "--json", cwd=self.work,
                      env={"PATH": "", "GILT_ARITHMETIC_WORDS": "1"})
        self.assertEqual(limited.returncode, 2, limited)
        report = json.loads(limited.stdout)
        self.assertEqual(report["status"], "incomplete")
        issue, = report["diagnostics"]
        self.assertEqual(issue["code"], "unsupported-limit")
        self.assertIn("GILT_ARITHMETIC_WORDS", issue["message"])
        self.source.write_text("fn f(x:i7)->i7 {x}")
        result = run(driver, "check", self.source, cwd=self.work, env={"PATH": ""})
        self.assertEqual((result.returncode, result.stdout), (2, ""))
        self.assertIn("invalid parameter type at bytes 7..9: i7", result.stderr)

    def test_exhaustive_domains(self):
        source = self.work / "domains.gilt"
        source.write_text("fn pair(x:u8,y:u8)->u8 requires x<=y; ensures result+x==y; {y-x}\n"
                          "fn flip(x:bool)->bool ensures result!=x; {!x}\n"
                          "fn empty(x:bool)->bool requires false; {x}\n"
                          "fn large(x:u8,y:u8,z:bool)->bool {z}\n"
                          "fn wide(x:u64)->u64 {x}\n"
                          "fn tagged(x:Option<u8>)->u8 {0}\n"
                          "fn pair_opt(x:Option<u8>,y:Option<u8>)->u8 {0}\n"
                          "fn other(x:Option<bool>)->u8 {0}\n"
                          "fn reply(x:Result<bool,bool>)->u8 {0}\n"
                          "fn text(x:string)->string {x}\n")
        failed = run(self.tool, "check", source, "--json",
                     cwd=self.work, env={"PATH": ""})
        self.assertEqual((failed.returncode, failed.stderr), (1, ""))
        report = json.loads(failed.stdout)
        self.assertEqual([(f["status"], f["total_inputs"], f["admitted_inputs"])
                          for f in report["functions"]], [
            ("verified", 65536, 32896), ("verified", 2, 2), ("failed", 2, 0),
            ("inconclusive", 131072, 0), ("inconclusive", MAX, 0), ("verified", 257, 257),
            ("inconclusive", 66049, 0), ("verified", 3, 3), ("verified", 4, 4),
            ("inconclusive", MAX, 0)])
        self.assertEqual([d["code"] for d in report["diagnostics"]],
                         ["vacuous-contract", "verification-limit", "verification-limit", "verification-limit",
                          "verification-limit"])

    def test_versioned_check_scope(self):
        nested = self.project_fixture()
        human = run(self.tool, "--cli-version", "2", "check", "main.gilt", cwd=nested)
        self.assertEqual(human.returncode, 1)
        self.assertIn("  help: Check the spelling against the parameters and function declarations in this file.\n"
                      "failed  types  src/sub/main.gilt\n", human.stdout)
        for args, scope, sources in (
            (("--cli-version", "2", "check"), "project", ["src/helper.gilt", "src/sub/main.gilt"]),
            (("check", ".", "--cli-version", "2"), "selection", ["src/sub/main.gilt"]),
            (("--cli-version", "2", "check", "main.gilt"), "file", ["src/sub/main.gilt"]),
        ):
            result = run(self.tool, *args, "--json", cwd=nested, env={"PATH": ""})
            self.assertEqual((result.returncode, result.stderr), (1, ""), result)
            report = json.loads(result.stdout)
            self.assertEqual(report["rerun"], ["gilt", *args, "--json"])
            rows = report["results"]
            self.assertEqual([(r["phase"], r["id"], r["status"]) for r in rows[:6+len(sources)]], [
                ("scope", scope, "selected"), ("policy", "types", "selected"),
                *((phase, "types", "skipped") for phase in ("examples", "exhaustive", "proof", "baseline")),
                *(("source", source, "selected") for source in sources)])
            self.assertEqual(rows[-2]["diagnostic"]["message"], "unknown function `missing`")
            self.assertEqual(rows[-1], {"phase": "types", "id": "src/sub/main.gilt", "status": "failed"})
            streamed = run(self.tool, *args, "--jsonl", cwd=nested, env={"PATH": ""})
            self.assertEqual((streamed.returncode, streamed.stderr), (1, ""))
            *events, summary = map(json.loads, streamed.stdout.splitlines())
            self.assertEqual([event["result"] for event in events], rows)
            self.assertEqual(events[-2]["event"], "diagnostic")
            self.assertEqual(summary, {"schema_version": 2, "command": "check", "event": "summary",
                                       "status": "failed", "exit": 1, "rerun": ["gilt", *args, "--jsonl"]})

    def test_versioned_check_rejects_ambiguous_requests(self):
        self.source.write_text("fn keep(x:u8)->u8 {x}")
        for extra, detail in (
            (("--cli-version", "2"), "duplicate option: --cli-version"),
            (("--edition", "1", "--edition", "1"), "duplicate option: --edition"),
            (("--json",), "duplicate option: --json"),
            (("input.gilt",), "expected one path"),
        ):
            result = run(self.tool, "--cli-version", "2", "check", "input.gilt", *extra, "--json", cwd=self.work)
            self.assertEqual((result.returncode, result.stderr), (2, ""))
            self.assertEqual(json.loads(result.stdout)["results"], [
                {"phase": "command", "id": "check", "status": "error", "detail": detail}])

    def test_versioned_build(self):
        run(self.tool, "init", cwd=self.work, check=True)
        name = "src/main.gilt"
        contracts = json.loads((self.work / "contracts.json").read_text())
        (self.work / "review.json").write_text(json.dumps(contracts[name]))
        for flag, requires in (("--translation-timeout-ms", "--require-translation-validation"),
                               ("--replay-timeout-ms", "--require-replay")):
            result = run(self.tool, "--cli-version", "2", "build", "--out", "products", flag, "1",
                         "--json", cwd=self.work)
            self.assertEqual(result.returncode, 2, result)
            self.assertIn(f"{flag} requires {requires}", json.loads(result.stdout)["results"][0]["detail"])
            self.assertFalse((self.work / "products").exists())
        for args, product in ((("--cli-version", "2", "build", name, "--baseline", "review.json"), "file"),
                              (("build", ".", "--cli-version", "2"), "project")):
            invocation = (*args, "--target", "web", "--out", product, "--json")
            result = run(self.tool, *invocation, cwd=self.work)
            self.assertEqual(result.returncode, 0, result)
            report = json.loads(result.stdout)
            self.assertEqual(report["command"], "build")
            self.assertEqual(report["rerun"], ["gilt", *invocation])
            output = self.work / product
            if product == "project":
                output /= name
            evidence = json.loads((output / "build.json").read_text())
            artifact = output / "program.mjs"
            original = artifact.read_bytes()
            self.assertEqual(evidence["artifacts"][0]["sha256"], hashlib.sha256(original).hexdigest())
            phases = {row["phase"]: row for row in report["results"]}
            self.assertEqual(phases["source-proof"]["status"], "passed")
            for phase in ("certificate-replay", "executable-validation"):
                self.assertEqual(phases[phase]["status"], "skipped")
            built = phases["artifact"]
            self.assertEqual(built["id"], str(artifact.relative_to(self.work)))
            self.assertEqual(built["sha256"], hashlib.sha256(original).hexdigest())
            self.assertEqual(built["entry_points"], ["matches_byte"])
            self.assertEqual(built["target"], "web")
            self.assertEqual(run(self.tool, *invocation, cwd=self.work).returncode, 2)
            self.assertEqual(artifact.read_bytes(), original)
        contracts["src/other.gilt"] = contracts[name]
        (self.work / "contracts.json").write_text(json.dumps(contracts))
        (self.work / "src/other.gilt").write_text("fn matches_byte(x:u8)->bool ensures result==(x==7); {false}")
        failed = run(self.tool, *args, "--out", "rejected", "--jsonl", cwd=self.work)
        self.assertEqual(failed.returncode, 1, failed)
        *events, summary = map(json.loads, failed.stdout.splitlines())
        self.assertEqual(summary["exit"], 1)
        self.assertNotIn("artifact", [event["result"]["phase"] for event in events])
        self.assertFalse((self.work / "rejected").exists())

    def test_versioned_build_replay(self):
        _, baseline, producer, _, proof = self.boolean_certificate()
        certificate = self.work / "proof.json"
        args = (self.tool, "--cli-version", "2", "build", self.source, "--baseline", baseline,
                "--target", "web", "--require-replay", certificate, "--out", self.out, "--json")
        env = dict(os.environ, GILT_REPLAY_PRODUCER_SHA256=producer)
        for case, status in ((proof | {"steps": ["1", "1", ""]}, 1), (proof, 0)):
            certificate.write_text(json.dumps(case))
            result = run(*args, env=env, cwd=self.work)
            self.assertEqual(result.returncode, status, result)
            rows = json.loads(result.stdout)["results"]
            replay = next(row for row in rows if row["phase"] == "certificate-replay")
            self.assertEqual(replay["status"], "failed" if status else "passed")
            self.assertEqual(self.out.exists(), status == 0)
        self.assertEqual(replay["evidence"]["function"], "flip")

    def test_versioned_protected_build(self):
        source, baseline, producer, obligation, proof = self.boolean_certificate()
        run(self.tool, "init", cwd=self.work, check=True)
        name = "src/main.gilt"
        candidate = self.work / name
        candidate.write_text(source + "test yes { !flip(true) }\n")
        run(self.tool, "fmt", candidate, check=True)
        (self.work / "expected.gilt").write_text("test checked { flip(true) == false }\n")
        snapshot = json.loads(baseline.read_text())
        (self.work / "contracts.json").write_text(json.dumps({name: snapshot}))
        obligation["source_sha256"] = hashlib.sha256(candidate.read_bytes()).hexdigest()
        canonical = json.dumps(snapshot, sort_keys=True, separators=(",", ":")).encode()
        obligation["baseline_sha256"] = hashlib.sha256(canonical).hexdigest()
        (self.work / "proof.json").write_text(json.dumps(proof))
        run("git", "init", "-q", cwd=self.work, check=True)
        run("git", "add", ".", cwd=self.work, check=True)
        run("git", "-c", "user.name=Test", "-c", "user.email=test@example.org",
            "-c", "commit.gpgsign=false", "commit", "-qm", "Reviewed flip", cwd=self.work, check=True)
        args = (self.tool, "--cli-version", "2", "verify", "--trusted-ref", "HEAD", "--target", "web",
                "--require-replay", "proof.json", "--out", "products", "--json")
        env = dict(os.environ, GILT_REPLAY_PRODUCER_SHA256=producer)
        node = self.work / "node"
        node.write_text('#!/bin/sh\nprintf "\\n" >> "$SOURCE"\nexec "$REAL_NODE" "$@"\n')
        node.chmod(0o700)
        changed = run(*args, env=dict(env, PATH=f"{self.work}:{env['PATH']}", SOURCE=str(candidate),
                                     REAL_NODE=shutil.which("node")), cwd=self.work)
        self.assertEqual(changed.returncode, 1, changed)
        phases = [row["phase"] for row in json.loads(changed.stdout)["results"]]
        self.assertIn("source-changed", phases)
        self.assertNotIn("artifact", phases)
        self.assertFalse((self.work / "products").exists())
        run("git", "restore", name, cwd=self.work, check=True)
        result = run(*args, env=env, cwd=self.work)
        self.assertEqual(result.returncode, 0, result)
        rows = {r["phase"]: r for r in json.loads(result.stdout)["results"]}
        self.assertEqual(rows["certificate-replay"]["status"], "passed")
        self.assertEqual(rows["artifact"]["trusted_tree"], rows["trusted-tree"]["id"])
        self.assertEqual(rows["artifact"]["source_sha256"], obligation["source_sha256"])
        self.assertTrue((self.work / "products" / name / "program.mjs").is_file())

    def reviewed_source(self, original, example, functions, **review):
        run(self.tool, "init", cwd=self.work, check=True)
        manifest = self.work / "gilt.json"
        policy = json.loads(manifest.read_text())
        policy["verify"]["denyWarnings"] = False
        manifest.write_text(json.dumps(policy))
        name = "src/main.gilt"
        source = self.work / name
        source.write_text(original)
        run(self.tool, "fmt", source, check=True)
        (self.work / "expected.gilt").write_text(example + "\n")
        snapshot = {"schema_version": 1, "semantics": "proof-pure-unsigned-v2", "functions": functions}
        snapshot.update(review)
        (self.work / "contracts.json").write_text(json.dumps({name: snapshot}))
        run("git", "init", "-q", cwd=self.work, check=True)
        run("git", "add", ".", cwd=self.work, check=True)
        run("git", "-c", "user.name=Test", "-c", "user.email=test@example.org",
            "-c", "commit.gpgsign=false", "commit", "-qm", "Reviewed project", cwd=self.work, check=True)
        return source

    def review_compilers(self):
        if "GILT_REFERENCE" in os.environ:
            yield self.reference()
        yield self.tool

    def test_pinned_file_review(self):
        source = ("fn helper(x:bool)->bool {x}\n"
                  "fn accept(x:bool)->bool ensures result == helper(x); {x}\n")
        self.source.write_text(source)
        refused = self.work / "refused.json"
        for flag, code in (("--modular", "unsupported-proof"), ("--json", "unsupported-option"),
                           ("--pin-dependencies", "unsupported-option")):
            with self.subTest(flag=flag):
                result = run(self.tool, "baseline", self.source, "--pin-dependencies", "--out", refused, flag)
                self.assertEqual(result.returncode, 2, result)
                if flag == "--json":
                    report = json.loads(result.stdout)
                    self.assertEqual(report["status"], "invalid")
                    self.assertEqual(report["diagnostics"][0]["code"], code)
                else:
                    self.assertIn(f"invalid [{code}]", result.stderr)
                self.assertFalse(refused.exists())
        paths = []
        for index, tool in enumerate(self.review_compilers()):
            path = self.work / f"snapshot{index}.json"
            run(tool, "baseline", self.source, "--pin-dependencies", "--out", path, check=True)
            data = json.loads(path.read_bytes())
            self.assertEqual(data["schema_version"], 2)
            self.assertEqual(data["definitions"], {"helper": "x"})
            self.assertEqual(data["bindings"]["accept"]["targets"], [["function:helper", "bool"]])
            paths.append((path, path.read_bytes()))
        edited = source.replace("; {x}", "; {!!x}")
        for text, code in ((source, 0), (edited, 0), (edited.replace("{x}", "{!!x}"), 1)):
            self.source.write_text(text)
            for path, original in paths:
                for tool in self.review_compilers():
                    with self.subTest(tool=tool, text=text, path=path):
                        result = run(tool, "prove", self.source, "--baseline", path, "--json")
                        self.assertEqual(result.returncode, code, result)
                        report = json.loads(result.stdout)
                        self.assertEqual(report["status"], "failed" if code else "passed")
                        if code:
                            self.assertEqual(report["diagnostics"][0]["code"], "dependency-changed")
                            self.assertIn("`helper`", report["diagnostics"][0]["message"])
                        self.assertEqual(path.read_bytes(), original)

    def test_versioned_pinned_review(self):
        original = """fn key(x:u8)->u8 {x}
            fn valid(x:u8)->bool {convert<uint16>(x) == 7}
            fn rule(x:u8)->bool {valid(key(x))}
            fn accept(x:u8)->bool requires rule(key(x)); ensures result == rule(x); {x == 7}
            test first {accept(7)}"""
        predicate = {"parameters": [["x", "u8"]], "returns": "bool", "requires": [], "ensures": []}
        valid = ["function:valid", "bool"]
        rule = ["function:rule", "bool"]
        source = self.reviewed_source(original, "test allowed {accept(7)}", {
            "key": predicate | {"returns": "u8"}, "valid": predicate, "rule": predicate,
            "accept": predicate | {"requires": ["rule(key(x))"], "ensures": ["(result == rule(x))"]}},
            schema_version=2, definitions={"key": "x", "valid": "(convert<u16>(x) == 7)", "rule": "valid(key(x))"},
            bindings={name: {"layouts": {}, "targets": targets} for name, targets in
                      (("key", []), ("valid", []), ("rule", [valid, ["function:key", "u8"]]),
                       ("accept", [rule, ["function:key", "int"], rule]))})
        for edit, status in ((original, 0), (original.replace("uint16", "uint32"), 1)):
            source.write_text(edit)
            run(self.tool, "fmt", source, check=True)
            for tool in self.review_compilers():
                result = run(tool, "--cli-version", "2", "verify", "--trusted-ref", "HEAD",
                             "--json", cwd=self.work)
                self.assertEqual(result.returncode, status, result)
                rows = {r["phase"]: r["status"] for r in json.loads(result.stdout)["results"]}
                self.assertEqual(rows["proof"], "blocked" if status else "passed")

    def test_versioned_pinned_bindings(self):
        layouts = {"Gate": {"record": ["flag: Flag"]}, "Flag": {"enum": ["Off", "On(bool)"]}}
        predicate = {"parameters": [["x", "bool"]], "returns": "bool", "requires": [], "ensures": []}
        source = self.reviewed_source("""record Gate { flag: Flag }
            enum Flag { Off, On(bool) }
            fn gate(x:bool)->Gate {Gate { flag: On(x) }}
            fn rule(x:bool)->bool {gate(x).flag == On(x)}
            fn accept(x:bool)->bool ensures result == rule(x); {true}
            test first {accept(true)}""", "test allowed {accept(false)}", {
                "gate": predicate | {"returns": "Gate", "layouts": layouts}, "rule": predicate,
                "accept": predicate | {"ensures": ["(result == rule(x))"]}},
            schema_version=2, definitions={"gate": "Gate { flag: On(x) }", "rule": "(gate(x).flag == On(x))"},
            bindings={
                "gate": {"layouts": layouts, "targets": [["constructor:1", "Flag"]]},
                "rule": {"layouts": layouts, "targets": [["function:gate", "Gate"], ["constructor:1", "Flag"]]},
                "accept": {"layouts": {}, "targets": [["function:rule", "bool"]]}})
        name = str(source.relative_to(self.work))
        contracts = self.work / "contracts.json"
        original = contracts.read_text()
        for change in ("none", "order", "type", "tag", "layout", "definition", "extra", "schema", "semantics",
                       "candidate"):
            review = json.loads(original)[name]
            binding = review["bindings"]["rule"]
            if change == "order":
                binding["targets"].reverse()
            if change == "type":
                binding["targets"][0][1] = "Flag"
            if change == "tag":
                binding["targets"][1][0] = "constructor:0"
            if change == "layout":
                binding["layouts"]["Flag"]["enum"].reverse()
            if change == "definition":
                del review["definitions"]["gate"]
            if change == "extra":
                review["definitions"]["accept"] = "true"
            if change == "schema":
                review["schema_version"] = 1
            if change == "semantics":
                review["semantics"] = "proof-pure-unsigned-v1"
            if change == "candidate":
                body = "(On(x) == gate(x).flag)"
                source.write_text(source.read_text().replace(review["definitions"]["rule"], body))
                review["definitions"]["rule"] = body
                binding["targets"].reverse()
            contracts.write_text(json.dumps({name: review}))
            run("git", "add", "contracts.json", cwd=self.work, check=True)
            tree = run("git", "write-tree", cwd=self.work, check=True).stdout.strip()
            for tool in self.review_compilers():
                with self.subTest(change=change, tool=tool):
                    result = run(tool, "verify", "--cli-version", "2", name, "--trusted-ref", tree,
                                 "--allow-compatible", "--json", cwd=self.work)
                    self.assertEqual(result.returncode, int(change != "none"), result)
                    rows = {r["phase"]: r["status"] for r in json.loads(result.stdout)["results"]}
                    self.assertEqual(rows["proof"], "passed" if change == "none" else "blocked")

    def test_versioned_pinned_constructor(self):
        predicate = {"parameters": [["x", "bool"]], "returns": "bool", "requires": [], "ensures": []}
        layout = {"Flag": {"enum": ["Choice(bool)"]}}
        original = """enum Flag { Choice(bool) }
            fn Choice(x:bool)->bool {true}
            fn wrap(x:bool)->Flag {Choice(x)}
            fn accept(x:bool)->bool ensures wrap(x) == Choice(x); {true}
            test first {accept(true)}"""
        source = self.reviewed_source(original, "test allowed {accept(false)}", {
            "Choice": predicate, "wrap": predicate | {"returns": "Flag", "layouts": layout},
            "accept": predicate | {"ensures": ["(wrap(x) == Choice(x))"]}},
            schema_version=2, definitions={"wrap": "Choice(x)"}, bindings={
                "Choice": {"targets": [], "layouts": {}},
                "wrap": {"targets": [["constructor:0", "Flag"]], "layouts": layout},
                "accept": {"targets": [["function:wrap", "Flag"], ["constructor:0", "Flag"]], "layouts": layout}})
        source.write_text(original.replace("{true}", "{false}", 1))
        run(self.tool, "fmt", source, check=True)
        for tool in self.review_compilers():
            result = run(tool, "verify", "--cli-version", "2", "--trusted-ref", "HEAD", "--jsonl", cwd=self.work)
            self.assertEqual(result.returncode, 0, result)

    def test_versioned_pinned_integer_types(self):
        layout = {"u16": {"record": ["v: bool"]}}
        source = self.reviewed_source("""record u16 { v: bool }
            fn same(a:u16,c:uint16)->bool {true}
            fn tagged(a:Option<u16>,b:Option<u16>)->bool {true}
            fn accept(x:bool)->bool ensures result == same(u16 { v: x },1); {true}
            test first {accept(true)}""", "test allowed {accept(false)}", {
                "same": {"parameters": [["a", "u16"], ["c", "uint16"]], "returns": "bool",
                         "requires": [], "ensures": [], "layouts": layout},
                "tagged": {"parameters": [["a", "Option<u16>"], ["b", "Option<u16>"]], "returns": "bool",
                           "requires": [], "ensures": [],
                           "layouts": layout | {"Option<u16>": {"enum": ["None", "Some(u16)"]}}},
                "accept": {"parameters": [["x", "bool"]], "returns": "bool", "requires": [],
                           "ensures": ["(result == same(u16 { v: x }, 1))"]}},
            schema_version=2, distinct_integer_types=True, definitions={"same": "true"}, bindings={
                "same": {"targets": [], "layouts": {}},
                "tagged": {"targets": [], "layouts": {}},
                "accept": {"targets": [["function:same", "bool"]], "layouts": layout}})
        contracts = self.work / "contracts.json"
        review = json.loads(contracts.read_text())
        for ambiguous in (False, True):
            if ambiguous:
                del review[str(source.relative_to(self.work))]["distinct_integer_types"]
                contracts.write_text(json.dumps(review))
                run("git", "add", "contracts.json", cwd=self.work, check=True)
            tree = run("git", "write-tree", cwd=self.work, check=True).stdout.strip()
            for tool in self.review_compilers():
                result = run(tool, "verify", "--cli-version", "2", "--trusted-ref", tree, cwd=self.work)
                self.assertEqual(result.returncode, int(ambiguous), result)

    def test_versioned_pinned_cycle(self):
        predicate = {"parameters": [["n", "u8"]], "returns": "bool", "requires": [], "ensures": []}
        self.reviewed_source("""fn rule(n:u8)->bool decreases n; {if n == 0 {true} else {rule(n-1)}}
            fn policy(n:u8)->bool requires rule(n); {true}
            test first {policy(0)}""", "test allowed {policy(1)}", {
                "rule": predicate | {"decreases": "n"}, "policy": predicate | {"requires": ["rule(n)"]}},
            schema_version=2, definitions={"rule": "if (n == 0) { true } else { rule((n - 1)) }"},
            bindings={name: {"targets": [["function:rule", "bool"]], "layouts": {}} for name in ("rule", "policy")})
        for tool in self.review_compilers():
            result = run(tool, "verify", "--cli-version", "2", "--trusted-ref", "HEAD", "--json", cwd=self.work)
            self.assertEqual(result.returncode, 1, result)
            rows = {r["phase"]: r["status"] for r in json.loads(result.stdout)["results"]}
            self.assertEqual(rows["proof"], "blocked")

    def reviewed_induction(self, pinned):
        original = """fn initial(s:u8)->bool {s == 0}
            fn valid(s:u8)->bool {s == 0}
            fn invariant(s:u8)->bool {valid(s)}
            fn admitted(s:u8,e:bool)->bool {true}
            fn step(s:u8,e:bool)->u8 {s}
            test first {initial(0)}"""
        predicate = {"parameters": [["s", "u8"]], "returns": "bool", "requires": [], "ensures": []}
        admitted = predicate | {"parameters": [["s", "u8"], ["e", "bool"]]}
        functions = {"initial": predicate, "valid": predicate, "invariant": predicate,
                     "admitted": admitted, "step": admitted | {"returns": "u8"}}
        review = {}
        if pinned:
            review = dict(schema_version=2, definitions={},
                          bindings={name: {"targets": [], "layouts": {}} for name in functions})
        source = self.reviewed_source(original, "test allowed {admitted(0,true)}", functions, **review)
        return original, source

    def test_versioned_pinned_induction(self):
        original, source = self.reviewed_induction(True)
        for edit, status in ((original, 0), (original.replace("valid(s)", "true"), 1),
                             (original.replace("valid(s:u8)->bool {s == 0}", "valid(s:u8)->bool {true}"), 1)):
            source.write_text(edit)
            run(self.tool, "fmt", source, check=True)
            for tool in self.review_compilers():
                result = run(tool, "verify", "--cli-version", "2", "--trusted-ref", "HEAD", "--json", cwd=self.work)
                self.assertEqual(result.returncode, status, result)
                rows = {r["phase"]: r["status"] for r in json.loads(result.stdout)["results"]}
                self.assertEqual(rows["symbolic-induction"], "blocked" if status else "passed")

    def test_versioned_protected_dependencies(self):
        original = """fn valid(x:u8)->bool ensures result == (x == 7); {x == 7}
            fn rule(x:u8)->bool ensures result == (x == 7); {valid(x)}
            fn accept(x:u8)->bool ensures result == rule(x); {x == 7}
            test first {accept(7)}"""
        contract = {"parameters": [["x", "u8"]], "returns": "bool", "requires": [],
                    "ensures": ["(result == (x == 7))"]}
        source = self.reviewed_source(original, "test allowed {accept(7)}", {
            "valid": contract, "rule": contract, "accept": contract | {"ensures": ["(result == rule(x))"]}})
        for edit, status in ((original, 0), (original.replace("{x == 7}", "{7 == x}", 1), 1),
                             (original.replace("{x == 7}\n            test", "{7 == x}\n            test"), 0)):
            source.write_text(edit)
            run(self.tool, "fmt", source, check=True)
            for selection in ((), ("src/main.gilt", "--allow-compatible")):
                for tool in self.review_compilers():
                    result = run(tool, "--cli-version", "2", "verify", "--trusted-ref", "HEAD",
                                 *selection, "--json", cwd=self.work)
                    self.assertEqual(result.returncode, status, result)
                    rows = {r["phase"]: r["status"] for r in json.loads(result.stdout)["results"]}
                    self.assertEqual(rows["proof"], "blocked" if status else "passed")
                    if status:
                        issues = [r["diagnostic"] for r in json.loads(result.stdout)["results"] if "diagnostic" in r]
                        issue = next(d for d in issues if d["code"] == "review-required")
                        self.assertIn("valid", issue["message"])
                        self.assertIn("7 == x", source.read_text()[issue["start"]:issue["end"]])

    def test_versioned_protected_induction(self):
        original, source = self.reviewed_induction(False)
        for edit, status, phase in ((original, 0, "passed"), (original.replace("{s}", "{1}"), 1, "failed"),
                                    (original.replace("valid(s)", "true"), 1, "blocked")):
            source.write_text(edit)
            run(self.tool, "fmt", source, check=True)
            for tool in self.review_compilers():
                result = run(tool, "--cli-version", "2", "verify", "--trusted-ref", "HEAD", "--json", cwd=self.work)
                self.assertEqual(result.returncode, status, result)
                rows = {r["phase"]: r["status"] for r in json.loads(result.stdout)["results"]}
                self.assertEqual(rows["symbolic-induction"], phase)
                if phase != "blocked":
                    proof = next(r for r in json.loads(result.stdout)["results"] if r["phase"] == "symbolic-induction")
                    self.assertEqual((proof["initial"], proof["step"]), ("passed", phase))
                    self.assertEqual((proof["state_type"], proof["event_type"]), ("u8", "bool"))
                if phase == "failed":
                    self.assertIn("step-invariant", result.stdout)

    def test_versioned_compatible_review(self):
        original = """fn seven(x:u8)->bool ensures result == (x == 7); {x == 7}
            fn accept(x:u8)->bool ensures result == (x == 7); {seven(x)}
            fn any(x:u8)->bool ensures x != 7 || result; {x == 7}
            test first {accept(7)}"""
        contract = {"parameters": [["x", "u8"]], "returns": "bool", "requires": [],
                    "ensures": ["(result == (x == 7))"]}
        source = self.reviewed_source(original, "test allowed {accept(7)}", {
            "seven": contract, "accept": contract, "any": contract | {"ensures": ["((x != 7) || result)"]}})
        saved = (self.work / "contracts.json").read_bytes()
        rewrite = original.replace("result == (x == 7)", "(7 == x) == result")
        for edit, status, comparison in (
                (rewrite, 0, "equivalent"),
                (rewrite.replace("{seven(x)}", "{x == 7 || x == 9}"), 1, "equivalent"),
                (original.replace("ensures", "requires x != 0; ensures", 1), 1, "lost-input"),
                (original.replace("ensures", "ensures x == 9 ||", 1), 1, "new-result")):
            source.write_text(edit)
            run(self.tool, "fmt", source, check=True)
            for tool in self.review_compilers():
                args = (tool, "--cli-version", "2", "verify", "--trusted-ref", "HEAD")
                exact = run(*args, cwd=self.work)
                self.assertEqual(exact.returncode, 1, exact)
                result = run(*args, "--allow-compatible", "--json", cwd=self.work)
                self.assertEqual(result.returncode, status, result)
                rows = json.loads(result.stdout)["results"]
                outcomes = {r["id"]: r["status"] for r in rows if r["phase"] == "comparison"}
                self.assertEqual(outcomes["src/main.gilt::seven"], comparison)
                if comparison == "new-result":
                    evidence = next(r["comparison"] for r in rows if r["phase"] == "comparison")
                    self.assertEqual(evidence["inputs"], {"x": "9"})
                    self.assertIs(evidence["result"], True)
                    issues = [r["diagnostic"] for r in rows if "diagnostic" in r]
                    issue = next(d for d in issues if d["code"] == "review-required")
                    self.assertIn("x == 9", source.read_text()[issue["start"]:issue["end"]])
                if comparison == "equivalent":
                    self.assertEqual(outcomes["src/main.gilt::accept"], comparison)
                self.assertEqual((self.work / "contracts.json").read_bytes(), saved)
        incomplete = run(*args, "--allow-compatible", "--jsonl", cwd=self.work,
                         env=dict(os.environ, GILT_Z3="/missing"))
        self.assertEqual(incomplete.returncode, 3, incomplete)
        self.assertIn("incomplete", incomplete.stdout)
        source.write_text(original.replace("x != 7 || result", "result == (x == 7)"))
        run(self.tool, "fmt", source, check=True)
        for tool in self.review_compilers():
            args = (tool, "verify", "src/main.gilt", "--cli-version", "2", "--trusted-ref", "HEAD",
                    "--allow-compatible")
            result = run(*args, "--jsonl", cwd=self.work, check=True)
            *events, summary = map(json.loads, result.stdout.splitlines())
            self.assertEqual(summary["exit"], 0)
            row = next(e["result"] for e in events if e.get("result", {}).get("phase") == "comparison")
            self.assertEqual((row["id"], row["status"]), ("src/main.gilt::any", "compatible"))
            self.assertIn("compatible  comparison", run(*args, cwd=self.work, check=True).stdout)

    def test_versioned_protected_review(self):
        run(self.tool, "init", cwd=self.work, check=True)
        run("git", "init", "-q", cwd=self.work, check=True)
        run("git", "add", ".", cwd=self.work, check=True)
        run("git", "-c", "user.name=Test", "-c", "user.email=test@example.org",
            "-c", "commit.gpgsign=false", "commit", "-qm", "Reviewed project", cwd=self.work, check=True)
        missing = run(self.tool, "--cli-version", "2", "verify", "--json", cwd=self.work)
        self.assertEqual(missing.returncode, 2, missing)
        self.assertIn("--trusted-ref", json.loads(missing.stdout)["results"][0]["detail"])
        for args, scope in ((("--cli-version", "2", "verify"), "project"),
                            (("verify", "src/main.gilt", "--cli-version", "2"), "file")):
            result = run(self.tool, *args, "--trusted-ref", "HEAD", "--json", cwd=self.work)
            self.assertEqual(result.returncode, 0, result)
            rows = json.loads(result.stdout)["results"]
            self.assertEqual([r["id"] for r in rows[1:3]], [scope, "protected"])
            self.assertIn({"phase": "baseline", "status": "passed", "id": "src/main.gilt"}, rows)
        refused = run(self.tool, *args, "--trusted-ref", "HEAD", "--out", "products", "--json", cwd=self.work)
        self.assertEqual(refused.returncode, 2, refused)
        self.assertIn("protected builds require", refused.stdout)
        self.assertFalse((self.work / "products").exists())
        (self.work / "src/main.gilt").write_text((self.work / "src/main.gilt").read_text().split("test seven")[0])
        missing_example = run(self.tool, *args, "--trusted-ref", "HEAD", "--json", cwd=self.work)
        self.assertEqual(missing_example.returncode, 1, missing_example)
        self.assertIn("missing-source-examples", missing_example.stdout)
        blocked = run(self.tool, *args, "--trusted-ref", "HEAD", "--out", "products",
                      "--require-replay", "proof.json", "--jsonl", cwd=self.work)
        self.assertEqual(blocked.returncode, 1, blocked)
        *events, summary = map(json.loads, blocked.stdout.splitlines())
        self.assertEqual(summary["exit"], 1)
        phases = {e["result"]["phase"]: e["result"]["status"] for e in events}
        self.assertEqual(phases["certificate-replay"], "blocked")
        self.assertEqual(phases["executable-validation"], "skipped")
        self.assertFalse((self.work / "products").exists())
        (self.work / "expected.gilt").write_text("test changed {true}")
        result = run(self.tool, *args, "--trusted-ref", "HEAD", "--jsonl", cwd=self.work)
        self.assertEqual(result.returncode, 2, result)
        self.assertIn("trusted input changed: expected.gilt", result.stdout)

    def test_versioned_symbolic_scope(self):
        self.source.write_text("fn keep(x:u8)->u8 ensures result==x; {x} test wrong {false}")
        (self.work / "gilt.json").write_text(json.dumps({
            "edition": 1, "sources": ["input.gilt"], "verify": {"proof": "required", "contracts": "absent.json"}}))
        for args, scope in ((("--cli-version", "2", "prove", "input.gilt"), "file"),
                            (("prove", "--cli-version", "2"), "project")):
            result = run(self.tool, *args, "--json", cwd=self.work)
            self.assertEqual(result.returncode, 0, result)
            report = json.loads(result.stdout)
            self.assertEqual(report["command"], "prove")
            self.assertEqual(report["rerun"], ["gilt", *args, "--json"])
            rows = report["results"]
            self.assertEqual([row["id"] for row in rows[:2]], [scope, "symbolic"])
            self.assertEqual([row["phase"] for row in rows if row["status"] == "skipped"],
                             ["examples", "exhaustive", "baseline", "certificate", "executable"])
            self.assertEqual([(r["phase"], r["id"], r["status"]) for r in rows[-3:]],
                             [("types", "input.gilt", "passed"), ("function", "input.gilt::keep", "verified"),
                              ("proof", "input.gilt", "passed")])
            self.assertEqual(rows[-2]["contract"], "fn keep(x:u8)->u8 ensures result==x;")
            self.assertEqual((rows[-2]["non_vacuity"], rows[-2]["counterexample_query"]), ("sat", "unsat"))
        self.source.write_text("fn keep(x:u8)->u8 ensures result==x; {0}")
        failed = run(self.tool, *args, "--jsonl", cwd=self.work)
        self.assertEqual(failed.returncode, 1, failed)
        *events, summary = map(json.loads, failed.stdout.splitlines())
        self.assertEqual(summary["exit"], 1)
        self.assertTrue(next(e["result"] for e in events if e["result"]["phase"] == "function")["counterexample_replayed"])

    def test_versioned_proof_incomplete(self):
        self.source.write_text("enum Flag { Off, On }\nfn same(x: Flag) -> Flag ensures result == x; { x }\n")
        args = (self.tool, "--cli-version", "2", "prove", self.source, "--json")
        rows = json.loads(run(*args, check=True).stdout)["results"]
        self.assertEqual(rows[-2]["contract"], "fn same(x: Flag) -> Flag ensures result == x;")
        original = self.source.read_text()
        self.source.write_text(original.replace("{ x }", "{ Off }"))
        failed = run(*args)
        self.assertEqual(failed.returncode, 1, failed)
        phases = {row["phase"]: row for row in json.loads(failed.stdout)["results"]}
        self.assertTrue(phases["function"]["counterexample_replayed"])
        self.assertEqual(phases["diagnostic"]["diagnostic"]["counterexample"], {"x": "On"})
        self.source.write_text(original)
        solver = self.work / "solver"
        solver.write_text('#!/bin/sh\nif [ "$1" = -version ]; then echo "Z3 version fixture"; exit; fi\n'
                          'cat >/dev/null\nprintf "sat\\nunknown\\n"\n')
        solver.chmod(0o700)
        for z3 in (str(solver), "/missing"):
            result = run(*args, env=dict(os.environ, GILT_Z3=z3))
            self.assertEqual(result.returncode, 3, result)
            self.assertEqual(json.loads(result.stdout)["status"], "incomplete")

    def test_exhaustive_decimal_witnesses(self):
        (self.work / "gilt.json").write_text(json.dumps({
            "edition": 1, "sources": ["input.gilt"], "verify": {"proof": "required", "contracts": "absent.json"}}))
        for ty, body, witness in (
                ("i8", "false", "-128"), ("u8", "x!=255", "255"),
                ("i16", "false", "-32768"), ("u16", "false", "0"),
                ("bool", "false", False),
                ("Result<i8,u8>", "false", {"case": "Ok", "payload": "-128"}),
                ("Result<bool,u8>", "match x {Ok(b)=>true,Err(n)=>n!=255}", {"case": "Err", "payload": "255"}),
                ("Option<u8>", "match x {None=>true,Some(n)=>n!=0}", {"case": "Some", "payload": "0"}),
                ("Option<bool>", "false", {"case": "None", "payload": None}),
                ("Option<Result<bool,i8>>", "match x {None=>true,Some(r)=>match r {Ok(b)=>true,Err(n)=>n!=127}}",
                 {"case": "Some", "payload": {"case": "Err", "payload": "127"}}),
                ("Box", "false", {"record": "Box", "fields": {"v": {"case": "Ok", "payload": "-128"}, "ok": False}})):
            prefix = "record Box { v:Result<i8,bool>, ok:bool }\n" if ty == "Box" else ""
            self.source.write_text(prefix + f"fn read(x:{ty})->bool ensures result; {{{body}}}\n")
            for tool in self.review_compilers():
                for args in (("--cli-version", "2", "exhaustive", "input.gilt", "--json"),
                             ("exhaustive", "--jsonl")):
                    with self.subTest(tool=tool, ty=ty, args=args):
                        result = run(tool, *args, cwd=self.work)
                        self.assertEqual(result.returncode, 1, result)
                        if args[-1] == "--jsonl":
                            *events, summary = map(json.loads, result.stdout.splitlines())
                            rows = [e["result"] for e in events]
                        else:
                            summary = json.loads(result.stdout)
                            rows = summary["results"]
                        self.assertEqual(summary["exit"], 1)
                        issue, = [row["diagnostic"] for row in rows if row["phase"] == "diagnostic"]
                        self.assertEqual(issue["code"], "postcondition")
                        self.assertEqual(json.dumps(issue["counterexample"], sort_keys=True),
                                         json.dumps({"x": witness}, sort_keys=True))
        self.source.write_text("fn reply(x:Result<i8,u8>)->bool ensures result; {false}\n")
        for tool in self.review_compilers():
            human = run(tool, "exhaustive", "input.gilt", cwd=self.work)
            self.assertEqual(human.returncode, 1, human)
            self.assertIn('counterexample: {"x":{"case":"Ok","payload":-128}}', human.stdout + human.stderr)
            original = run(tool, "check", "input.gilt", "--json", cwd=self.work)
            self.assertEqual(original.returncode, 1, original)
            issue, = json.loads(original.stdout)["diagnostics"]
            self.assertEqual(issue["counterexample"], {"x": {"case": "Ok", "payload": -128}})

    def test_versioned_exhaustive_scope(self):
        (self.work / "gilt.json").write_text(json.dumps({
            "edition": 1, "sources": ["input.gilt"], "verify": {"proof": "required", "contracts": "absent.json"}}))
        for args in (("--cli-version", "2", "exhaustive"), ("exhaustive", "input.gilt", "--cli-version", "2"),
                     ("exhaustive",)):
            self.source.write_text("fn keep(x:u8)->u8 ensures result==x; {x} test wrong {false}")
            result = run(self.tool, *args, "--json", cwd=self.work, env={"PATH": ""})
            self.assertEqual(result.returncode, 0, result)
            row = json.loads(result.stdout)["results"][-1]
            self.assertEqual((row["phase"], row["id"], row["total_inputs"], row["admitted_inputs"], row["limit"]),
                             ("exhaustive", "input.gilt::keep", 256, 256, 65536))
            self.source.write_text("fn keep(x:u8)->u8 ensures result==x; {0}")
            failed = run(self.tool, *args, "--jsonl", cwd=self.work)
            self.assertEqual(failed.returncode, 1, failed)
            *events, summary = map(json.loads, failed.stdout.splitlines())
            self.assertEqual(summary["rerun"], ["gilt", *args, "--jsonl"])
            self.assertEqual(events[-1]["result"]["diagnostic"]["counterexample"], {"x": "1"})
            self.source.write_text("fn keep(x:u64)->u64 {x}")
            self.assertEqual(run(self.tool, *args, cwd=self.work).returncode, 3)
        self.source.write_text("enum Flag { Off, On }\nfn same(x: Flag) -> Flag { x }\n")
        result = run(self.tool, "--cli-version", "2", "exhaustive", self.source, "--json", cwd=self.work)
        self.assertEqual(result.returncode, 0, result)
        row = json.loads(result.stdout)["results"][-1]
        self.assertEqual((row["total_inputs"], row["admitted_inputs"]), (2, 2))
        self.source.write_text("fn keep(x:Option<bool>)->Option<bool> {x}")
        for tool in self.review_compilers():
            result = run(tool, "--cli-version", "2", "exhaustive", self.source, "--json", cwd=self.work, check=True)
            row = json.loads(result.stdout)["results"][-1]
            self.assertEqual((row["total_inputs"], row["admitted_inputs"]), (3, 3))
        self.source.write_text("fn keep(x:Result<bool,bool>)->Result<bool,bool> {x}")
        for tool in self.review_compilers():
            result = run(tool, "--cli-version", "2", "exhaustive", self.source, "--json", cwd=self.work, check=True)
            row = json.loads(result.stdout)["results"][-1]
            self.assertEqual((row["total_inputs"], row["admitted_inputs"]), (4, 4))

    def test_exhaustive_unbounded_string(self):
        (self.work / "gilt.json").write_text(json.dumps({
            "edition": 1, "sources": ["input.gilt"], "verify": {"proof": "required", "contracts": "absent.json"}}))
        self.source.write_text("fn keep(x:string)->string {x}\n")
        for tool in self.review_compilers():
            for args in (("--cli-version", "2", "exhaustive", "input.gilt"), ("exhaustive",)):
                human = run(tool, *args, cwd=self.work)
                self.assertEqual(human.returncode, 3, human)
                self.assertIn("error[verification-limit]", human.stdout)
                for flag in ("--json", "--jsonl"):
                    with self.subTest(tool=tool, args=args, flag=flag):
                        result = run(tool, *args, flag, cwd=self.work)
                        self.assertEqual(result.returncode, 3, result)
                        *events, summary = map(json.loads, result.stdout.splitlines())
                        self.assertEqual(summary["status"], "incomplete")
                        rows = summary["results"] if flag == "--json" else [e["result"] for e in events]
                        function, = [r for r in rows if r["phase"] == "exhaustive"]
                        self.assertEqual((function["status"], function["total_inputs"], function["admitted_inputs"]),
                                         ("inconclusive", None, 0))
                        issue, = [r["diagnostic"] for r in rows if "diagnostic" in r]
                        self.assertEqual(issue["code"], "verification-limit")
                        self.assertIn("unbounded string input", issue["message"])

    def test_versioned_examples(self):
        self.source.write_text("fn keep(x:u8)->u8 ensures result==x; {0} test zero {keep(0)==0}")
        extra = self.work / "cases.gilt"
        extra.write_text("test one {keep(1)==1} test good {keep(0)==0}")
        for args in (("--cli-version", "2", "test", "input.gilt", "--examples", "cases.gilt"),
                     ("test", "--cli-version", "2")):
            if args[0] == "test":
                (self.work / "gilt.json").write_text(json.dumps({
                    "edition": 1, "sources": ["input.gilt"], "verify": {"proof": "required",
                    "contracts": "absent.json", "examples": {"input.gilt": "cases.gilt"}}}))
            for selection, status, counts in (((), 1, [(1, 0, 0), (2, 1, 0)]),
                                               (("--exact", "cases.gilt::good"), 0, [(0, 0, 1), (1, 0, 1)])):
                result = run(self.tool, *args, *selection, "--json", cwd=self.work, env={"PATH": ""})
                self.assertEqual(result.returncode, status, result)
                rows = json.loads(result.stdout)["results"]
                self.assertEqual([(r["selected"], r["failed"], r["filtered"]) for r in rows[-2:]], counts)
                self.assertIn({"phase": "test", "id": "cases.gilt::good", "status": "passed",
                               "kind": "independent"}, rows)
                self.assertFalse((self.work / ".gilt/failed.json").exists())

    def test_offline_check_guidance(self):
        skill = run(self.tool, "skills", env={"PATH": ""}, check=True).stdout
        self.assertIn("`gilt check FILE --json` runs the same exhaustive check", skill)
        self.assertIn("`gilt check FILE --jsonl` checks types only", skill)
        self.assertIn("`gilt --cli-version 2 check PATH` checks types only", skill)
        for source, hint in (
            ("fn f(x:u8)->u8 ensures result==x; {0}", "Trace the returned value"),
            ("fn f(x:u8)->u8 requires false; {x}", "Find one input"),
            ("fn f(x:u8)->u8 {x+1}", "Check the boundary case"),
            ("fn f(x:u8)->u8 requires x>0; {x} fn g()->u8 {f(0)}", "Check that the arguments"),
        ):
            self.source.write_text(source)
            result = run(self.tool, "check", self.source, env={"PATH": ""})
            self.assertEqual(result.returncode, 1, result)
            self.assertIn("  help: " + hint, result.stdout)

    def test_project_check_json_before_file_selects_types(self):
        driver = self.tool
        env = {"PATH": ""}
        run(driver, "init", cwd=self.work, env=env, check=True)
        (self.work / "tests/broken.gilt").write_text("fn f(x:u8)->bool { x }\n")
        result = run(driver, "check", "--json", "src/main.gilt", cwd=self.work, env=env)
        self.assertEqual((result.returncode, result.stderr), (0, ""))
        self.assertEqual(json.loads(result.stdout)["results"], [
            {"phase": "types", "id": "src/main.gilt", "status": "passed"}])
        legacy = run(driver, "check", "src/main.gilt", "--json", cwd=self.work, env=env)
        self.assertEqual(legacy.returncode, 0, legacy.stderr)
        self.assertEqual(json.loads(legacy.stdout)["evidence_kind"], "exhaustive-verification")

    def test_project_init_requires_immediate_edition_value(self):
        driver = self.tool
        result = run(driver, "init", "--edition", "--json", "1", "demo",
                     cwd=self.work, env={"PATH": ""})
        self.assertEqual(list(self.work.iterdir()), [])
        self.assertEqual((result.returncode, result.stderr), (2, ""))
        self.assertEqual(json.loads(result.stdout)["results"], [
            {"phase": "command", "id": "init", "status": "error",
             "detail": "--edition requires a value"}])

    @unittest.skipUnless(platform.system() == "Linux" and platform.machine() == "x86_64",
                         "requires Linux x86-64")
    def test_gilt_selected_tests(self):
        for backend in ("c", "direct"):
            with self.subTest(backend=backend):
                stage = self.work / backend
                run(self.tool, "rebuild", stage, "--backend", backend, check=True)
                check_stage(stage)
                stage = stage.rename(self.work / f"moved {backend}")
                project = self.work / f"project {backend}"
                project.mkdir()
                self.check_selected_tests(stage / "gilt-driver", project)

    def check_selected_tests(self, driver, project):
        context = {"cwd": project, "env": {"PATH": ""}}
        run(driver, "init", check=True, **context)
        main = project / "src/main.gilt"
        main.write_text("test one { true } test two { false }")
        other = project / "tests/other.gilt"
        other.write_text("test one { false }")
        trusted = project / "expected.gilt"
        trusted.write_text("test two { true }")
        listed = run(driver, "test", "--list", "--filter", "::one", **context)
        self.assertEqual(listed.returncode, 0, listed.stderr)
        self.assertIn("listed  test  src/main.gilt::one", listed.stdout)
        self.assertIn("listed  test  tests/other.gilt::one", listed.stdout)
        self.assertIn("2 selected, 1 filtered out\ntest: passed", listed.stdout)
        state = project / ".gilt/failed.json"
        self.assertFalse(state.exists())
        self.assertIn("listed  trusted-example  src/main.gilt::two", listed.stdout)
        bad = run(driver, "test", "--exact", "--json", "src/main.gilt::one", **context)
        self.assertEqual(bad.returncode, 2, bad.stdout)
        self.assertFalse(state.exists())
        failed = run(driver, "test", other, "--edition", "1", "--jsonl", **context)
        self.assertEqual(failed.returncode, 1, failed.stdout)
        self.assertEqual(json.loads(failed.stdout.splitlines()[-1])["exit"], 1)
        self.assertEqual(json.loads(state.read_text()), ["tests/other.gilt::one"])
        other.write_text("test renamed { false }")
        removed = run(driver, "test", "--failed", **context)
        self.assertEqual(removed.returncode, 1)
        self.assertIn("failed  removed  tests/other.gilt::one", removed.stdout)
        self.assertEqual(json.loads(state.read_text()), ["tests/other.gilt::one"])
        main.write_text("fn matches_byte(x:u8)->bool { true } test two { true } test one { true }")
        trusted.write_text("test two { !(matches_byte(8)) } test one { matches_byte(7) }")
        for option, value in [("--exact", "src/main.gilt::two"), ("--filter", "main.gilt::one")]:
            result = run(driver, "test", option, value, "--json", **context)
            self.assertEqual(result.returncode, 1, result.stdout)
            rows = json.loads(result.stdout)["results"]
            self.assertEqual([(r["phase"], r["id"], r["status"]) for r in rows[:-1]], [
                ("test", value if option == "--exact" else "src/main.gilt::one", "passed"),
                ("trusted-example", "src/main.gilt::two", "failed"),
                ("trusted-example", "src/main.gilt::one", "passed")])
            self.assertEqual(rows[-1]["detail"], "1 selected, 2 filtered out")
        self.assertEqual(json.loads(state.read_text()), ["src/main.gilt::trusted::two"])
        retry = run(driver, "test", "--failed", "--list", "--json", check=True, **context)
        self.assertEqual([(r["phase"], r["id"]) for r in json.loads(retry.stdout)["results"]],
                         [("trusted-example", "src/main.gilt::two"), ("selection", "test")])
        before = state.read_bytes()
        main.write_text(main.read_text().replace("{ true }", "{ x==7 }", 1))
        samples = driver.with_name("samples")
        runner = samples.rename(driver.with_name("runner"))
        for fault in ["kill -TERM $$", "printf 'success\\nsrc/main.gilt::trusted::two\\n"
                                      "filtered\\nsrc/main.gilt::trusted::one'"]:
            samples.write_text('#!/bin/sh\nread -r id < "$4"\ncase "$id" in\n'
                               f'  *::trusted) {fault} ;;\n'
                               '  *) exec "${0%/*}/runner" "$@" ;;\nesac\n')
            samples.chmod(0o755)
            interrupted = run(driver, "test", "--failed", "--jsonl", **context)
            self.assertEqual(interrupted.returncode, 3, interrupted.stdout)
            self.assertEqual(json.loads(interrupted.stdout.splitlines()[-1])["status"], "incomplete")
            self.assertEqual(state.read_bytes(), before)
        runner.replace(samples)
        repaired = run(driver, "test", "--failed", "--jsonl", check=True, **context)
        events = [json.loads(line) for line in repaired.stdout.splitlines()]
        self.assertEqual(events[0]["result"]["phase"], "trusted-example")
        self.assertEqual(events[1]["result"]["detail"], "1 selected, 3 filtered out")
        self.assertEqual(events[-1], {"event": "summary", "command": "test", "exit": 0,
                         "rerun": ["gilt", "test", "--failed", "--jsonl"],
                         "schema_version": 2, "status": "passed"})
        self.assertEqual(json.loads(state.read_text()), [])

    def test_gilt_project_driver(self):
        for backend in ("c", "direct"):
            stage = self.work / backend
            run(self.tool, "rebuild", stage, "--backend", backend, check=True)
            check_stage(stage)
            stage = stage.rename(self.work / f"moved {backend}")
            driver = stage / "gilt-driver"
            root = self.work / f"new project {backend}"
            env = {"PATH": ""}
            created = run(driver, "init", root, cwd=self.work, env=env)
            self.assertEqual((created.returncode, created.stdout, created.stderr),
                             (0, "passed  init  gilt.json\ninit: passed\n", ""))
            self.assertEqual(json.loads((root / "gilt.json").read_text())["sources"],
                             ["src", "tests"])
            main = root / "src/main.gilt"
            self.assertEqual(main.read_bytes(), (root / "benches/byte.gilt").read_bytes())
            self.assertIn("matches_byte(6)", (root / "expected.gilt").read_text())
            contracts = json.loads((root / "contracts.json").read_text())
            self.assertEqual(contracts["src/main.gilt"]["functions"]["matches_byte"]["ensures"],
                             ["(result == (x == 7))"])
            nested = root / "src/sub"
            nested.mkdir()
            extra = root / "tests/a.gilt"
            extra.write_text("fn f(x:u8)->u8 { x }\n")

            def check(*args):
                return run(driver, "check", *args, cwd=nested, env=env)

            both = "passed  types  src/main.gilt\npassed  types  tests/a.gilt\ncheck: passed\n"
            result = check()
            self.assertEqual((result.returncode, result.stdout, result.stderr), (0, both, ""))
            boundary = nested.parent / ".git"
            boundary.touch()
            blocked = check("--json")
            self.assertEqual(blocked.returncode, 2)
            self.assertIn("no gilt.json found", json.loads(blocked.stdout)["results"][0]["detail"])
            boundary.unlink()
            exhaustive = check("../main.gilt", "--json")
            self.assertEqual(exhaustive.returncode, 0, exhaustive.stderr)
            self.assertEqual(json.loads(exhaustive.stdout)["functions"], [
                {"name": "matches_byte", "status": "verified", "admitted_inputs": 256, "total_inputs": 256}])
            tested = run(driver, "test", "../main.gilt", cwd=nested, env=env, check=True)
            self.assertEqual(tested.stdout, "matches_byte: verified (256 admitted inputs / 256 total)\n"
                             "passed; 1 tests passed\n")
            selected = check("../main.gilt", "--edition", "1")
            self.assertEqual(selected.stdout, "passed  types  src/main.gilt\ncheck: passed\n")
            extra.write_text("fn f(x:u8)->bool {\n    x\n}\n")
            failure = check()
            message = "expected `bool`, found `u8`"
            self.assertEqual((failure.returncode, failure.stdout, failure.stderr), (1,
                f"passed  types  src/main.gilt\nerror[type]: {message}\n"
                " --> tests/a.gilt:2:5\n2 |     x\n  |     ^\n"
                "failed  types  tests/a.gilt\ncheck: failed\n", ""))
            good = {"phase": "types", "id": "src/main.gilt", "status": "passed"}
            bad = {"phase": "types", "id": "tests/a.gilt", "status": "failed"}
            diagnostic = {"phase": "diagnostic", "id": bad["id"], "status": "error",
                          "line": 2, "column": 5,
                          "diagnostic": {"start": 23, "end": 24, "code": "type",
                                         "message": message, "counterexample": None}}
            summary = {"schema_version": 2, "event": "summary", "command": "check",
                       "exit": 1, "status": "failed", "rerun": ["gilt", "check", "--json"]}
            report = check("--json")
            self.assertEqual((report.returncode, report.stderr), (1, ""))
            self.assertEqual(json.loads(report.stdout), dict(summary, results=[good, diagnostic, bad]))
            stream = check("--jsonl")
            self.assertEqual((stream.returncode, stream.stderr), (1, ""))
            self.assertEqual([json.loads(line) for line in stream.stdout.splitlines()], [
                {"schema_version": 2, "event": "result", "result": good},
                {"schema_version": 2, "event": "diagnostic", "result": diagnostic},
                {"schema_version": 2, "event": "result", "result": bad},
                dict(summary, rerun=["gilt", "check", "--jsonl"])])
            self.assertEqual(check("../main.gilt", "--jsonl").returncode, 0)
            extra.write_text("fn f(x:u8)->bool {\n    x == 7\n}\n")
            repaired = check()
            self.assertEqual((repaired.returncode, repaired.stdout, repaired.stderr), (0, both, ""))
            limited = run(driver, "check", "--jsonl", cwd=nested,
                          env=dict(env, GILT_TOKEN_BYTES="1"))
            self.assertEqual(limited.returncode, 3)
            self.assertEqual(json.loads(limited.stdout.splitlines()[-1])["status"], "incomplete")
            main.write_text("keep")
            self.assertEqual(run(driver, "init", root, env=env).returncode, 2)
            self.assertEqual(main.read_text(), "keep")

    def test_project_driver_matches_reference(self):
        reference = self.reference()
        driver = self.tool
        expected = self.work / "reference"
        root = self.work / "standalone"
        fixtures = ((reference, expected), (driver, root))
        for tool, directory in fixtures:
            directory.mkdir()
            run(tool, "init", cwd=directory, env={"PATH": ""}, check=True)
        for path in expected.rglob("*"):
            if path.is_file():
                self.assertEqual((root / path.relative_to(expected)).read_bytes(), path.read_bytes())
        for body in ("x == 7", "x", "x == 7"):
            for _, directory in fixtures:
                (directory / "tests/extra.gilt").write_text(f"fn f(x:u8)->bool {{\n    {body}\n}}\n")
            for args in ((), ("--json",), ("--jsonl",), ("../tests/extra.gilt", "--jsonl"),
                         ("--json", "main.gilt")):
                results = []
                for tool, directory in fixtures:
                    result = run(tool, "check", *args, cwd=directory / "src", env={"PATH": ""})
                    output = result.stdout
                    if args:
                        output = [json.loads(row) for row in output.splitlines()]
                    results.append((result.returncode, output, result.stderr))
                self.assertEqual(*results)

    def test_gilt_fmt_driver(self):
        original = b" " * 65537 + b"fn f(x:u8)->u8{x}"
        formatted = b"fn f(x: u8) -> u8\n{\n    x\n}\n"
        for backend in ("c", "direct"):
            stage = self.work / backend
            run(self.tool, "rebuild", stage, "--backend", backend, check=True)
            check_stage(stage)
            stage = stage.rename(self.work / f"moved {backend}")
            source = self.work / "long input.gilt"
            source.write_bytes(original)
            source.chmod(0o640)
            command = (stage / "gilt-driver", "fmt", source)
            context = {"cwd": self.work, "env": {"PATH": ""}}
            check = run(*command, "--check", **context)
            self.assertEqual((check.returncode, check.stdout, check.stderr),
                             (1, "", f"{source} needs formatting\n"))
            self.assertEqual(source.read_bytes(), original)
            for args in ((), ("--check",)):
                result = run(*command, *args, **context)
                self.assertEqual((result.returncode, result.stdout, result.stderr), (0, "", ""))
                self.assertEqual(source.read_bytes(), formatted)
                self.assertEqual(source.stat().st_mode & 0o777, 0o640)
            for invalid, message, location in (
                (b"fn f(x:u8)->u8{\n  @\n}", "unexpected character", "2:3\n2 |   @\n  |   ^"),
                (b"fn f(x:u8)->u8{\n x\n", "expected `}`", "3:1\n3 | \n  | ^"),
                (b"fn f(x:u8)->u8\n{", "expected expression", "2:2\n2 | {\n  |  ^"),
                (b"fn f(x:u8)->u8{\n x + }", "expected expression", "2:6\n2 |  x + }\n  |      ^"),
                (b"fn broken {", "expected `(`", "1:11\n1 | fn broken {\n  |           ^"),
                (b"fn f(x:u8->u8{x}", "expected `)`", "1:10\n1 | fn f(x:u8->u8{x}\n  |          ^^"),
                (b"fn f(x:)->u8{x}", "expected a type",
                 "1:8\n1 | fn f(x:)->u8{x}\n  |        ^"),
                (b"fn f(x:Option<u8)", "expected `>`", "1:17\n1 | fn f(x:Option<u8)\n  |                 ^"),
                (b"fn f()->;", "expected a type",
                 "1:9\n1 | fn f()->;\n  |         ^"),
                (b"fn f()->u8{0;}", "expected `}`", "1:13\n1 | fn f()->u8{0;}\n  |             ^"),
                (b"fn f()->u8{if true {1}}", "expected `else`",
                 "1:23\n1 | fn f()->u8{if true {1}}\n  |                       ^"),
                (b"fn f()->u8{if true {1}", "expected `else`",
                 "1:23\n1 | fn f()->u8{if true {1}\n  |                       ^"),
                (b"fn f()->u8{if true {1} else if", "expected `{`",
                 "1:29\n1 | fn f()->u8{if true {1} else if\n  |                             ^^"),
                (b"test t {f(1 2)}", "expected `)`", "1:13\n1 | test t {f(1 2)}\n  |             ^"),
                (b"test t {!(1+}", "expected expression", "1:13\n1 | test t {!(1+}\n  |             ^"),
                (b"fn f()->u8 ensures true {}", "expected `;`",
                 "1:25\n1 | fn f()->u8 ensures true {}\n  |                         ^"),
                (b"test t {match x {None 1}}", "expected `=>`",
                 "1:23\n1 | test t {match x {None 1}}\n  |                       ^"),
                (b"test t {f(if true {1},2)}", "expected `else`",
                 "1:22\n1 | test t {f(if true {1},2)}\n  |                      ^"),
                (b"fn f()->u8{0}\n}", "expected `fn`", "2:1\n2 | }\n  | ^"),
                (b"oops", "expected `fn`", "1:1\n1 | oops\n  | ^^^^"),
            ):
                source.write_bytes(invalid)
                for args in ((), ("--check",)):
                    with self.subTest(backend=backend, source=source, invalid=invalid, args=args):
                        result = run(*command, *args, **context)
                        self.assertEqual((result.returncode, result.stdout, result.stderr),
                                         (1, f"error[syntax]: {message}\n --> {source}:{location}\n"
                                          "failed; 0 tests passed\n", ""))
                        self.assertEqual(source.read_bytes(), invalid)
            source.write_bytes(b"fn f()->u8{if true {1} else {2}}")
            run(*command, check=True, **context)
            self.assertEqual(source.read_bytes(), b"fn f() -> u8\n{\n    if true { 1 } else { 2 }\n}\n")
            run(*command, "--check", check=True, **context)
            source.write_bytes(original)
            if os.geteuid() != 0:
                source.chmod(0o440)
                failed = run(*command, **context)
                self.assertEqual(failed.returncode, 2)
                self.assertEqual(failed.stderr, f"gilt: {source}: cannot write formatted source\n")
                self.assertEqual(source.read_bytes(), original)
                source.chmod(0o640)
                self.work.chmod(0o500)
                try:
                    failed = run(*command, **context)
                finally:
                    self.work.chmod(0o700)
                self.assertEqual(failed.returncode, 2)
                self.assertEqual(failed.stderr, f"gilt: {source}: cannot write formatted source\n")
                self.assertEqual(source.read_bytes(), original)
            self.assertFalse(list(self.work.glob(".gilt.*")))

    def test_examples_are_not_proofs(self):
        source = "fn f(x:u8)->u8 ensures result==x; {0} test zero { f(0)==0 }"
        self.source.write_text(source)
        examples = run(self.tool, "samples", self.source, check=True,
                       env=dict(os.environ, GILT_Z3="/missing"))
        self.assertIn("examples passed: 1", examples.stdout)
        self.assertNotEqual(run(self.tool, "prove", self.source).returncode, 0)
        self.source.write_text(source.replace("f(0)", "f(1)"))
        self.assertNotEqual(run(self.tool, "samples", self.source).returncode, 0)

    def test_executable_contracts(self):
        original = (ROOT / "examples/transfer.gilt").read_text()
        short = original.split("{", 1)[0] + original.split("}", 1)[1].lstrip("\n")
        self.source.write_text(short)
        run(self.tool, "fmt", self.source, check=True)
        formatted = self.source.read_text()
        self.assertNotIn("{", formatted.split("fn debit")[0])
        run(self.tool, "fmt", self.source, "--check", check=True)
        reviewed = ROOT / "examples/transfer.contracts.json"
        run(self.tool, "prove", self.source, "--baseline", reviewed, check=True)
        run(self.tool, "samples", self.source, check=True)
        refused = run(self.tool, "preview", self.source, "--function", "can_transfer",
                      "--baseline", reviewed, "--expect", hashlib.sha256(self.source.read_bytes()).hexdigest(),
                      "--body", "false", "--json")
        self.assertNotEqual(refused.returncode, 0)
        self.assertEqual(json.loads(refused.stdout)["diagnostics"][0]["code"], "preview-scope")
        self.assertEqual(self.source.read_text(), formatted)
        header = "fn next(x: u8) -> u8 "
        self.source.write_text(header + "requires x < 255; ensures result == x + 1; ensures result > x;")
        run(self.tool, "prove", self.source, check=True)
        for clause in ("result >= x", "result == result", "result == x + 1",
                       "result == x; ensures result > x", "result == x && true"):
            with self.subTest(clause=clause):
                self.source.write_text(header + f"ensures {clause};")
                self.assertNotEqual(run(self.tool, "prove", self.source).returncode, 0)

    @unittest.skipIf(MISSING, "requires Wasm tools")
    def test_executable_contract_targets(self):
        header = "fn eligible(age: u8) -> bool ensures result == (age >= 18);"
        self.trusted.write_text(header + " { age >= 18 }\n")
        self.source.write_text(header + "\n")
        self.build(("--target", "all"), check=True)
        result = run(self.out / "program", input="0 17\n0 18\n", check=True)
        self.assertEqual(result.stdout, "0\n1\n")
        run("node", "--input-type=module", "-e", """
            import assert from 'node:assert/strict';
            import {readFileSync} from 'node:fs';
            import {eligible} from './program.mjs';
            const {instance} = await WebAssembly.instantiate(readFileSync('program.wasm'));
            for (const age of [17, 18]) {
                assert.equal(eligible(age), age >= 18);
                assert.equal(instance.exports.eligible(age), Number(age >= 18));
            }
        """, cwd=self.out, check=True)

    def test_formatter_round_trip_and_refusal(self):
        for name in ("counter.gilt", "transfer.gilt", "tail.gilt", "unions.gilt"):
            source = (ROOT / "examples" / name).read_text()
            self.source.write_text(source.strip())
            command = (self.tool, "fmt", self.source)
            self.assertNotEqual(run(*command, "--check").returncode, 0)
            self.assertEqual(self.source.read_text(), source.strip())
            run(*command, check=True)
            self.assertEqual(self.source.read_text(), source)
            run(*command, "--check", check=True)
        for prefix in ("// note", "/// API", "//! Module", "@"):
            original = prefix + "\n" + source
            self.source.write_text(original)
            self.assertNotEqual(run(*command).returncode, 0)
            self.assertEqual(self.source.read_text(), original)

    def test_reviewed_json(self):
        env = self.direct_env()
        source = ROOT / "examples/transfer.gilt"
        reviewed = ROOT / "examples/transfer.contracts.json"
        baseline = self.work / "trusted.json"
        command = (self.tool, "baseline", source, "--out", baseline)
        run(*command, check=True)
        self.assertEqual(json.loads(baseline.read_text()), json.loads(reviewed.read_text()))
        original = reviewed.read_text()
        baseline.write_text(original)
        self.assertNotEqual(run(*command).returncode, 0)
        self.assertEqual(baseline.read_text(), original)
        prove = (self.tool, "prove", source, "--baseline", baseline)
        run(*prove, env=env, check=True)
        self.assertEqual(baseline.read_bytes(), reviewed.read_bytes())
        baseline.write_text(original.replace('"returns"', r'"ret\u0075rns"'))
        run(*prove, env=env, check=True)
        for changed in (original.replace("amount <=", "amount <", 1),
                        original.replace(': 1,', ': 1, "extra": 1,'),
                        original.replace('"sender",', '"amount",', 1)):
            baseline.write_text(changed)
            self.assertEqual(run(*prove, env=env).returncode, 1)
            self.assertEqual(baseline.read_bytes(), changed.encode())
        for invalid in (
            original.replace('"returns":', r'"ret\u0075rns":"u8","returns":', 1),
            original.replace('"schema_version": 1', '"schema_version": 1.00000000000000001'),
            original.replace(': 1,', ': 1e0,'),
            original.replace(': 1,', ': 01,'),
            original.replace('"requires": []', '"requires": [1,]', 1),
            original.replace('"requires": []', '"requires": {"x":}', 1),
            original.replace('"credit":', r'"cr\u0065dit": {}, "credit":'),
            original + '{}',
            original[:-3],
        ):
            baseline.write_text(invalid)
            self.assertEqual(run(*prove, env=env).returncode, 2)
            self.assertEqual(baseline.read_bytes(), invalid.encode())

    def test_reviewed_source_protects_examples(self):
        env = self.direct_env()
        original = (ROOT / "examples/transfer.gilt").read_bytes()
        self.trusted.write_bytes(original)
        prove = (self.tool, "prove", self.source, "--baseline", self.trusted)
        self.source.write_bytes(original)
        run(*prove, env=env, check=True)
        self.assertEqual(self.trusted.read_bytes(), original)
        for candidate in (original.split(b"test empty_accounts")[0],
                          original.replace(b"transfer_laws(0, 0, 0, true)", b"true")):
            self.source.write_bytes(candidate)
            failed = run(*prove, env=env)
            self.assertEqual(failed.returncode, 1)
            self.assertIn("contract or test changed", failed.stderr)
            self.assertEqual(self.trusted.read_bytes(), original)

    def test_reject_unsafe_and_malformed_programs(self):
        for text in [
            "fn f(x:u8)->u8 requires x>0; {x} fn g(x:u8)->u8 {f(x)}",
            "fn f(x:u8)->u8 { (x+1)-1 }",
            "fn f(x:u8)->u8 { if x==0 { x } else { 1/(x-1) } }",
            "fn f(x:u8)->u8 requires x==0; requires 1/x>0; { x }",
            "fn f(x:u8)->u8 requires x!=x; { x }",
            "fn f(x:u8)->u8 { if true { x } else { 256 } }",
            "fn f(x:u8,y:u64)->bool { x==y }",
            "fn f(x:u8)->u8 { f(x) }",
            "fn f(x:bool)->u8 { x }",
            "fn f(x:u8)->u8 { x } test bad { f(1)==2 }",
            "fn f(x:u8)->u8 { x } fn g(x:u8)->bool ensures f(x+1)>0; { true }",
            "fn f(x:u8)->u8 { x } fn g(x:bool)->u8 { f(x) }",
            "fn f(x:u8)->u8 { x } fn g()->u8 { f() }",
            "fn f(x:u8)->bool { x || true }",
            "fn f(x:u8)->u8 { 1 @ 2 }",
            "fn f(x:u8)->u8 { x } test bad { true } @",
            "fn f(x:u64)->u64 { 18446744073709551616 }",
            "fn f(x:u64)->u64 { x*2 }",
            "fn f(x:u64)->u64 { 0-x }",
            "fn f(x:u64)->bool { 3+4*5==17 } test precedence { f(1) }",
        ]:
            with self.subTest(text=text):
                self.source.write_text(text)
                self.trusted.write_text(text)
                self.assertNotEqual(self.build().returncode, 0)
                self.assertFalse(self.out.exists())

    def test_reviewed_integer_aliases(self):
        reference = self.reference()
        reviewed = """fn byte(uint8:u8)->u8 ensures result==uint8; {uint8}
fn boolean(boolean:bool)->bool {boolean}
fn convert(uint64:Option<u8>)->Result<u8,u64> {
    match uint64 { Some(byte) => Ok(byte), None => Err(0) }
}
test uint64 {boolean(byte(2)<3)}"""
        aliases = reviewed.replace(":u8", ":byte").replace("->u8", "->uint8").replace(
            "Option<u8>", "Option<uint8>").replace("Result<u8,u64>", "Result<byte,uint64>")
        self.trusted.write_text(reviewed)
        snapshot = self.work / "reviewed.json"
        run(reference, "baseline", self.trusted, "--out", snapshot, check=True)
        original = snapshot.read_bytes()
        source = self.source
        source.write_text(aliases)
        for tool in (reference, self.tool):
            run(tool, "prove", source, "--baseline", snapshot, check=True)
        run(self.tool, "prove", source, "--baseline", self.trusted, check=True)
        run(self.tool, "fmt", source, check=True)
        run(self.tool, "fmt", source, "--check", check=True)
        formatted = source.read_text()
        self.assertIn("fn byte(uint8: u8) -> u8", formatted)
        self.assertIn("fn convert(uint64: Option<u8>) -> Result<u8, u64>", formatted)
        self.assertIn("Some(byte) => Ok(byte)", formatted)
        self.assertEqual(snapshot.read_bytes(), original)
        self.assertEqual(self.trusted.read_text(), reviewed)

    def test_invalid_integer_alias_spans(self):
        for ty, bad in [("boolean", "boolean"), ("Option<boolean>", "boolean"),
                        ("Result<Byte,uint64>", "Byte"), ("Result<byte,boolean>", "boolean")]:
            with self.subTest(ty=ty):
                source = f"// café\nfn f(x:uint64)->{ty} {{ x }}"
                self.source.write_text(source)
                start = source.encode().index(bad.encode())
                result = run(self.tool, "prove", self.source, "--json")
                self.assertEqual(result.returncode, 2)
                error, = json.loads(result.stdout)["diagnostics"]
                self.assertEqual((error["start"], error["end"], error["expression"]),
                                 (start, start + len(bad), bad))

    def test_installed_source_diagnostics(self):
        source = self.work / 'bad "input".gilt'
        for body, expression in [("x @ 1", "@"), ("missing(x)", "missing(x)"),
                                 ("x + true", "x + true"), ("other", "other")]:
            with self.subTest(body=body):
                text = f"// café\nfn f(x:u8)->u8 {{ {body} }}"
                source.write_text(text)
                start = text.encode().index(expression.encode())
                failed = run(self.tool, "prove", source)
                self.assertEqual(failed.returncode, 2)
                self.assertIn(str(source), failed.stderr)
                self.assertIn(f"bytes {start}..{start+len(expression)}", failed.stderr)
                self.assertIn(expression, failed.stderr)
                self.assertNotIn(".gilt.", failed.stderr)
                report = run(self.tool, "prove", source, "--json")
                self.assertEqual(report.returncode, 2)
                error, = json.loads(report.stdout)["diagnostics"]
                self.assertEqual(error["source"], str(source))
                self.assertEqual((error["start"], error["end"], error["expression"]),
                                 (start, start+len(expression), expression))

    def test_installed_contract_diagnostics(self):
        source = ROOT / "examples/transfer.gilt"
        changed = source.read_text().replace("(result <= sender)", "(result < sender)")
        self.source.write_text(changed)
        for reviewed in (source, source.with_suffix(".contracts.json")):
            with self.subTest(reviewed=reviewed):
                result = run(self.tool, "prove", self.source, "--baseline", reviewed, "--json")
                self.assertEqual(result.returncode, 1)
                error, = json.loads(result.stdout)["diagnostics"]
                self.assertEqual(error["source"], str(self.source))
                self.assertEqual(error["expression"], "(result < sender)")
                self.assertEqual(error["start"], changed.index("(result < sender)"))

    def test_large_reviewed_snapshot(self):
        baseline = self.work / "reviewed.json"
        reviewed = (ROOT / "examples/transfer.contracts.json").read_text()
        self.source.write_bytes((ROOT / "examples/transfer.gilt").read_bytes())
        args = (self.tool, "prove", self.source, "--baseline", baseline)
        for text, accepted in [(reviewed, True), (reviewed.replace('"functions"', '"func  tions"'), False),
                               (reviewed.replace('"functions"', '"functions":1 2,"extra"'), False)]:
            baseline.write_text("\n \t" * 25000 + text)
            before = baseline.read_bytes()
            self.assertEqual(run(*args).returncode == 0, accepted)
            self.assertEqual(baseline.read_bytes(), before)
        baseline.write_text('"' + "x" * 65536 + '"')
        self.assertNotEqual(run(*args).returncode, 0)
        exhausted = "[" + "1," * 32767 + "1]"
        baseline.write_text(exhausted)
        failed = run(self.tool, "build", self.source, "--baseline", baseline,
                     "--backend", "direct", "--out", self.out)
        self.assertEqual(failed.returncode, 2)
        self.assertIn("JSON storage exhausted", failed.stderr)
        self.assertFalse(self.out.exists())
        self.assertEqual(baseline.read_text(), exhausted)

    def test_large_contract_map(self):
        self.check_large_contract_map(self.tool)

    def check_large_contract_map(self, tool, env=None):
        project = self.work / "large-map"
        project.mkdir()
        (project / "gilt.json").write_text(json.dumps({
            "edition": 1, "sources": ["first.gilt", "last.gilt"],
            "verify": {"contracts": "review.json", "proof": "required"}}))
        parameter = "p" * 33000
        (project / "first.gilt").write_text(
            f"fn copy({parameter}: u8) -> u8\n    ensures (result == {parameter});\n{{\n    {parameter}\n}}\n")
        entry = project / "last.gilt"
        original = "fn answer(x: u8) -> u8\n    ensures (result == 42);\n{\n    42\n}\n"
        entry.write_text(original)

        def snapshot(name, arg, result):
            return {"schema_version": 1, "semantics": "proof-pure-unsigned-v2", "functions": {
                name: {"parameters": [[arg, "u8"]], "returns": "u8",
                       "requires": [], "ensures": [f"(result == {result})"]}}}

        first = snapshot("copy", parameter, parameter)
        reviewed = json.dumps({"first.gilt": first, "last.gilt": snapshot("answer", "x", "42")},
                              separators=(",", ":"))
        self.assertGreater(reviewed.index('"last.gilt"'), 65536)
        contracts = project / "review.json"
        contracts.write_text(reviewed)
        single = self.work / "copy.json"
        single.write_text(json.dumps(first, separators=(",", ":")))
        before = single.read_bytes()
        run(tool, "prove", project / "first.gilt", "--baseline", single, env=env, check=True)
        self.assertEqual(single.read_bytes(), before)
        args = (tool, "build", "--source", entry.name, "--backend", "direct", "--out")
        output = project / "good"
        run(*args, output, cwd=project, env=env, check=True)
        self.assertEqual(run(output / "program", input="0 9\n", check=True).stdout, "42\n")
        rejected = project / "bad"
        entry.write_text(original.replace("42", "41"))
        failed = run(*args, rejected, cwd=project, env=env)
        self.assertEqual(failed.returncode, 1, failed.stderr)
        self.assertIn("contract-changed", failed.stdout + failed.stderr)
        self.assertFalse(rejected.exists())
        self.assertEqual(contracts.read_text(), reviewed)
        entry.write_text(original)
        head, version, tail = reviewed.rpartition('"schema_version":1')
        for invalid in [reviewed[:-1], reviewed[:-1] + r',"f\u0069rst.gilt":{}}',
                        reviewed.replace("last.gilt", "last\0.gilt"),
                        head + version + ".0" + tail]:
            contracts.write_text(invalid)
            failed = run(*args, rejected, cwd=project, env=env)
            self.assertEqual(failed.returncode, 2, failed.stderr)
            self.assertIn("missing or invalid trusted project contracts", failed.stdout + failed.stderr)
            self.assertFalse(rejected.exists())
            self.assertEqual(contracts.read_text(), invalid)
        exhausted = reviewed[:-1] + ',"extra":[' + "1," * 32767 + "1]}"
        contracts.write_text(exhausted)
        failed = run(*args, rejected, cwd=project, env=env)
        self.assertEqual(failed.returncode, 3, failed.stderr)
        self.assertIn("JSON storage exhausted", failed.stdout + failed.stderr)
        self.assertFalse(rejected.exists())
        self.assertEqual(contracts.read_text(), exhausted)

    def test_examples_over_32768_nodes(self):
        body = "0+" * 132 + "0==0"
        program = "fn yes()->bool { true }\n" + "".join(
            f"test e{i} {{ {body} }}\n" for i in range(128))
        self.source.write_text(program)
        args = (self.tool, "samples", self.source)
        self.assertEqual(run(*args, check=True).stdout, "examples passed: 128\n")
        self.source.write_text(program.rstrip()[:-3] + "1 }")
        failed = run(*args)
        self.assertNotEqual(failed.returncode, 0)
        self.assertIn("e127 failed", failed.stderr)

    def test_sample_storage(self):
        self.check_sample_storage(self.tool)

    def check_sample_storage(self, tool, env=None):
        project = self.work / "capacity"
        project.mkdir()
        (project / "gilt.json").write_text(json.dumps({
            "edition": 1, "sources": ["sum.gilt"],
            "verify": {"contracts": "contracts.json", "proof": "required"},
        }))
        source = project / "sum.gilt"
        term = str(MAX)
        for _ in range(11):
            term = f"({term}+{term})"
        source.write_text(f"fn yes()->bool ensures {term} == 2048*{MAX}; {{true}} test sum {{ yes() }}")
        limited = dict(os.environ if env is None else env, GILT_ARITHMETIC_WORDS="65536")
        for args, status in [(("samples", source), 2), (("test",), 3)]:
            run(tool, *args, cwd=project, env=env, check=True)
            failed = run(tool, *args, cwd=project, env=limited)
            self.assertEqual(failed.returncode, status, failed.stderr)
            self.assertIn("arithmetic storage exhausted", failed.stdout + failed.stderr)
        limited = dict(os.environ if env is None else env, GILT_TOKEN_BYTES="16360")
        failed = run(tool, "check", cwd=project, env=limited)
        self.assertEqual(failed.returncode, 3, failed.stderr)
        self.assertIn("sum.gilt: token storage exhausted", failed.stdout)
        deep = "fn yes()->bool {true} test deep {" + "!" * 65537
        source.write_text(deep + "false}")
        run(tool, "test", cwd=project, env=env, check=True)
        source.write_text(deep + "true}")
        failed = run(tool, "samples", source, env=env)
        self.assertEqual(failed.returncode, 1, failed.stderr)
        self.assertIn("deep failed", failed.stderr)

    @unittest.skipUnless(platform.system() == "Linux" and platform.machine() == "x86_64",
                         "requires Linux x86-64")
    def test_large_source(self):
        self.check_large_source(self.tool)

    def test_expression_capacity(self):
        self.check_expression_capacity(self.tool)

    def check_expression_capacity(self, tool, env=None):
        reviewed = ("fn answer(x:bool)->bool ensures result==true; {true} "
                    "fn last(x:bool)->bool ensures result==true; {x||true}")
        self.trusted.write_text(reviewed)
        args = (tool, "build", self.source, "--baseline", self.trusted, "--backend", "direct")

        def execute(name, expression):
            self.source.write_text(reviewed.replace("{true}", "{" + expression + "}"))
            output = self.work / name
            run(*args, "--out", output, env=env, check=True)
            self.assertEqual(run(output / "program", input="0 0\n1 0\n", env=env, check=True).stdout,
                             "1\n1\n")

        for tokens in (16359, 16360, 16361, 32769, 65535, 65536, 65537):
            pairs, negate = divmod(tokens - 16 - 19 - 2*128 - 1, 2)
            terms = []
            for i in range(128):
                depth = pairs//128 + (i < pairs%128)
                terms.append("("*depth + "false" + ")"*depth)
            last = "!false" if negate else "true"
            execute(f"tokens-{tokens}", "||".join([*terms, last]))
        original = self.source.read_text()
        published = self.work / "tokens-65537"
        rejected = self.work / "failed-expression"

        def contents():
            return {p.name: p.read_bytes() for p in published.iterdir()}

        before = contents()
        self.source.write_text(original.replace("x||true", "x||false"))
        failed = run(*args, "--out", rejected, env=env)
        self.assertEqual(failed.returncode, 1, failed.stderr)
        self.assertIn("result==true", failed.stderr)
        self.assertFalse(rejected.exists())
        self.source.write_text(original)
        limited = dict(os.environ if env is None else env, GILT_TOKEN_BYTES="16360")
        failed = run(*args, "--out", rejected, env=limited)
        self.assertEqual(failed.returncode, 2, failed.stderr)
        self.assertIn("token storage exhausted", failed.stderr)
        self.assertFalse(rejected.exists())
        self.assertEqual(contents(), before)
        self.assertEqual(self.trusted.read_text(), reviewed)
        for depth in (511, 512, 513, 768):
            execute(f"group-{depth}", "("*(depth-1) + "true" + ")"*(depth-1))
            execute(f"tree-{depth}", "!"*(depth-1) + ("true" if depth%2 else "false"))
        zeros = "0"
        for _ in range(13):
            zeros = f"({zeros}+{zeros})"
        self.source.write_text(f"fn sum(x:u8)->u8 {{{zeros}+42}} test last {{sum(0)==42}}")
        result = run(tool, "samples", self.source, env=env, check=True)
        self.assertIn("examples passed: 1", result.stdout)

    def check_large_source(self, tool, env=None):
        reviewed = "fn answer(x:u8)->u8 ensures result==42; {42}"
        self.trusted.write_text(reviewed)
        args = ("build", self.source, "--baseline", self.trusted, "--backend", "direct")
        for size in (65535, 65536, 65537, 196609):
            candidate = reviewed.rjust(size)
            self.source.write_text(candidate)
            output = self.work / str(size)
            run(tool, *args, "--out", output, env=env, check=True)
            self.assertEqual(run(output / "program", input="0 7\n", env=env, check=True).stdout, "42\n")
            self.assertEqual(json.loads((output / "build.json").read_text())["source_sha256"],
                             hashlib.sha256(candidate.encode()).hexdigest())
        rejected = self.work / "truncated"
        self.source.write_text(candidate[:-1])
        failed = run(tool, *args, "--out", rejected, env=env)
        self.assertEqual(failed.returncode, 2)
        self.assertIn("unmatched delimiter", failed.stderr)
        self.assertFalse(rejected.exists())
        self.source.write_text(candidate.replace("{42}", "{41}"))
        failed = run(tool, *args, "--out", rejected, "--json", env=env)
        self.assertEqual(failed.returncode, 1)
        error, = json.loads(failed.stdout)["source_proof"]["diagnostics"]
        start = candidate.index("result==42")
        self.assertEqual((error["start"], error["end"], error["expression"]),
                         (start, start+10, "result==42"))
        self.assertFalse(rejected.exists())
        prefix = "fn answer(x:u8)->u8 ensures result==42; {"
        for size in (65535, 65536, 65537):
            zeros = size - len(prefix.replace(" ", "")) - len("42}")
            self.source.write_text(prefix + "0" * zeros + "42}")
            output = self.work / f"digits-{size}"
            run(tool, *args, "--out", output, env=env, check=True)
            self.assertEqual(run(output / "program", input="0 7\n", check=True).stdout, "42\n")
        self.assertEqual(self.trusted.read_text(), reviewed)
        name = "a" * 32768
        candidate = (f"fn answer(x:u8)->u8 ensures result==42; {{if {name}(x) {{42}} else {{41}}}}\n"
                     f"fn {name}(x:u8)->bool {{true}}")
        reviewed = f"fn answer(x:u8)->u8 ensures result==42; {{42}}\nfn {name}(x:u8)->bool {{true}}"
        self.trusted.write_text(reviewed)
        self.source.write_text(candidate)
        output = self.work / "significant"
        run(tool, *args, "--out", output, env=env, check=True)
        self.assertEqual(run(output / "program", input="0 7\n", check=True).stdout, "42\n")
        limited = dict(os.environ if env is None else env, GILT_TOKEN_BYTES="65536")
        result = run(tool, *args, "--out", rejected, env=limited)
        self.assertEqual(result.returncode, 2)
        self.assertIn("token storage exhausted", result.stderr)
        self.assertFalse(rejected.exists())
        self.source.write_text(candidate.replace("aaaa(x:u8)", "aaab(x:u8)"))
        failed = run(tool, *args, "--out", rejected, env=env)
        self.assertEqual(failed.returncode, 2)
        self.assertIn("unknown function", failed.stderr)
        self.assertFalse(rejected.exists())
        self.assertEqual(self.trusted.read_text(), reviewed)

    @unittest.skipUnless(platform.system() == "Linux" and platform.machine() == "x86_64",
                         "requires Linux x86-64")
    def test_runtime_lowering_capacity(self):
        self.check_runtime_storage(self.tool)

    def check_runtime_storage(self, tool, env=None):
        args = (tool, "runtime", self.source, "--backend", "direct", "--out", self.work / "depth")
        self.source.write_text("program { let a[]; a[511]=17; a[65536]=25; "
                               "print(a[511]+a[512]+a[65536]); print(a[arg(1)]); }")
        table = self.work / "table"
        run(*args[:-1], table, env=env, check=True)
        self.assertEqual(run(table / "program", "65536", check=True).stdout, "42\n25\n")
        exhausted = run(table / "program", str(MAX))
        self.assertEqual((exhausted.returncode, exhausted.stdout), (2, "42\n"))
        self.assertIn("table storage exhausted", exhausted.stderr)
        expression = "(" * 600 + "+".join(["1"] * 400) + ")" * 600
        self.source.write_text(f"program {{ print({expression}); }}")
        run(*args, env=env, check=True)
        self.assertEqual(run(args[-1] / "program", check=True).stdout, "400\n")
        limited = dict(os.environ if env is None else env, GILT_TOKEN_BYTES="16360")
        for count, term in [(13200, "1"), (2800, "1||1")]:
            self.source.write_text("program {" + f"print({term});" * count + "print(73);}")
            out = self.work / str(count)
            run(*args[:-1], out, env=env, check=True)
            self.assertEqual(run(out / "program", check=True).stdout, "1\n"*count + "73\n")
            published = (out / "program").read_bytes()
            failed = run(*args[:-1], self.work / "failed-storage", env=limited)
            self.assertEqual(failed.returncode, 2, failed.stderr)
            self.assertIn("token storage exhausted", failed.stderr)
            self.assertFalse((self.work / "failed-storage").exists())
            self.assertEqual((out / "program").read_bytes(), published)

    @unittest.skipUnless(platform.system() == "Linux" and platform.machine() == "x86_64",
                         "requires Linux x86-64")
    def test_large_runtime_source(self):
        self.source.write_text('program { //' + 'x'*131072 + '\nprint("a  // b"); }')
        for backend in ("c", "direct"):
            output = self.work / backend
            run(self.tool, "runtime", self.source, "--backend", backend, "--out", output, check=True)
            self.assertEqual(run(output / "program", check=True).stdout, "a  // b\n")
        name = "v" * 32768
        self.source.write_text(f"program {{ let {name}=73;\nprint({name}); }}")
        run(self.tool, "runtime", self.source, "--backend", "direct", "--out", self.out, check=True)
        self.assertEqual(run(self.out / "program", check=True).stdout, "73\n")

    def test_proof_keeps_opened_inputs(self):
        stage = self.work / "stage"
        stage.mkdir()
        for tool in self.tool.parent.iterdir():
            if tool.name in ("gilt-driver", "scalar.smt2"):
                shutil.copy(tool, stage)
            elif tool.name != "scan":
                (stage / tool.name).symlink_to(tool)
        scan = stage / "scan"
        scan.write_text('#!/bin/sh\nif [ -e replacement ]; then\n'
                        '  mv replacement input.gilt && mv substitute reviewed.gilt || exit 1\n'
                        'fi\nexec "$SCAN" "$@"\n')
        scan.chmod(0o700)
        reviewed = "fn keep(x:u8)->u8 ensures result==x; {x}"
        weaker = reviewed.replace("result==x", "true")
        for candidate, substitute, passed in [(weaker, weaker, False), (reviewed, weaker, True)]:
            self.source.write_text(candidate)
            self.trusted.write_text(reviewed)
            (self.work / "replacement").write_text(weaker)
            (self.work / "substitute").write_text(substitute)
            result = run(stage / "gilt-driver", "prove", self.source, "--baseline", self.trusted,
                         "--json", cwd=self.work, env=dict(os.environ, SCAN=str(self.tool.parent / "scan")))
            self.assertEqual(self.trusted.read_text(), substitute)
            self.assertEqual(self.source.read_text(), weaker)
            report = json.loads(result.stdout)
            self.assertEqual(report["source_sha256"], hashlib.sha256(candidate.encode()).hexdigest())
            self.assertEqual(report["baseline_sha256"], hashlib.sha256(reviewed.encode()).hexdigest())
            self.assertEqual(result.returncode == 0, passed, result)
            if not passed:
                self.assertIn("contract or test changed", result.stdout)
        self.trusted.unlink()
        self.trusted.hardlink_to(self.source)
        rejected = run(stage / "gilt-driver", "prove", self.source, "--baseline", self.trusted,
                       cwd=self.work)
        self.assertIn("separate", rejected.stderr)

    def test_inline_proof_requires_solver_version(self):
        self.source.write_text("fn keep(x:u8)->u8 {x}")
        solver = self.work / "solver"
        solver.write_text('#!/bin/sh\nif [ "$1" = -version ]; then echo "$VERSION"; exit "$STATUS"; fi\n'
                          'cat >/dev/null\nprintf "sat\\nunsat\\n"\n')
        solver.chmod(0o700)
        for version, status in (("bad", "0"), ("bad", "1"), ("Z3 version   ", "0")):
            env = dict(os.environ, GILT_Z3=str(solver), VERSION=version, STATUS=status)
            for tool in (self.reference(), self.tool):
                args = (tool, "prove", self.source)
                human = run(*args, env=env)
                self.assertEqual(human.returncode, 1, human)
                self.assertNotIn("passed:", human.stdout)
                result = run(*args, "--json", env=env)
                self.assertEqual(result.returncode, 1, result)
                report = json.loads(result.stdout)
                self.assertEqual((report["status"], report["solver_queries"]), ("failed", 0))
                self.assertEqual(report["diagnostics"][0]["code"], "solver")
        env = dict(os.environ, GILT_Z3=str(solver), VERSION="  Z3 version fixture  ", STATUS="0")
        for tool in (self.reference(), self.tool):
            result = run(tool, "prove", self.source, "--json", env=env, check=True)
            self.assertEqual(json.loads(result.stdout)["solver"], "Z3 version fixture")

    def test_inline_proof_replays_each_failure(self):
        self.source.write_text("fn first(x:u8)->u8 ensures result==x; {if x==255 {0} else {x}}\n"
                               "fn second(y:u8)->u8 ensures result==y; {if y==7 {0} else {y}}")
        args = ("prove", self.source)
        reference = run(self.reference(), *args, "--json")
        self.assertEqual(reference.returncode, 1, reference)
        expected = json.loads(reference.stdout)
        solver = self.work / "solver"
        solver.write_text('#!/bin/sh\nif [ "$1" = -in ]; then\n'
                          '  query=$(mktemp "$LOG/query.XXXXXXXX") || exit 1\n'
                          '  cat > "$query"\n  exec "$REAL" "$@" < "$query"\n'
                          'fi\nexec "$REAL" "$@"\n')
        solver.chmod(0o700)
        env = dict(os.environ, GILT_Z3=str(solver), LOG=str(self.work),
                   REAL=os.getenv("GILT_Z3", "z3"))
        tool = self.tool
        actual = run(tool, *args, "--json", env=env)
        self.assertEqual(actual.returncode, 1, actual)
        report = json.loads(actual.stdout)
        for key in ("status", "functions", "solver_queries"):
            self.assertEqual(report[key], expected[key])
        self.assertEqual([(d["function"], d["counterexample"]) for d in report["diagnostics"]],
                         [("first", {"x": "255"}), ("second", {"y": "7"})])
        self.assertCountEqual(report["query_sha256"].values(),
                              [hashlib.sha256(q.read_bytes()).hexdigest()
                               for q in self.work.glob("query.*")])
        human = run(tool, *args)
        self.assertEqual(human.returncode, 1, human)
        self.assertIn("x=255", human.stderr)
        self.assertIn("y=7", human.stderr)

    def test_inline_proof_replays_constants_without_requesting_values(self):
        self.source.write_text("fn first(x:u8)->u8 ensures result==x; {x+1} "
                               "fn second()->u8 ensures result==1; {0}")
        args = ("prove", self.source, "--json")
        expected = json.loads(run(self.reference(), *args).stdout)
        actual = run(self.tool, *args)
        self.assertEqual(actual.returncode, 1, actual)
        report = json.loads(actual.stdout)
        self.assertEqual(report["functions"], expected["functions"])
        self.assertEqual(report["solver_queries"], expected["solver_queries"])
        self.assertEqual(report["diagnostics"][1]["counterexample"], {})
        self.assertEqual(len(report["query_sha256"]), 2)

    def test_compare_inline_proof_report(self):
        source = ROOT / "examples/transfer.gilt"
        baseline = source.with_suffix(".contracts.json")
        solver = self.work / "solver"
        solver.write_text('#!/bin/sh\nif [ "$1" = -in ]; then\n'
                          '  cat > "$QUERY"\n  exec "$REAL" "$@" < "$QUERY"\n'
                          'fi\nexec "$REAL" "$@"\n')
        solver.chmod(0o700)
        query = self.work / "query"
        env = dict(os.environ, GILT_Z3=str(solver), QUERY=str(query),
                   REAL=os.getenv("GILT_Z3", "z3"))
        for path, options, status in [(source, ("--baseline", baseline), 0),
                                      (ROOT / "examples/broken.gilt", (), 1)]:
            args = ("prove", path, *options, "--json")
            reference = run(self.reference(), *args)
            actual = run(self.tool, *args, env=env)
            self.assertEqual(reference.returncode, status, reference)
            self.assertEqual(actual.returncode, status, actual)
            expected = json.loads(reference.stdout)
            report = json.loads(actual.stdout)
            self.assertLessEqual(expected.keys(), report.keys())
            for key in ("schema_version", "semantics", "source_sha256", "baseline_sha256",
                        "solver", "status", "functions", "tests_passed", "solver_queries",
                        "cache_hits", "proof_mode"):
                self.assertEqual(report[key], expected[key], key)
            self.assertGreater(report["elapsed_ms"], 0)
            self.assertIn(hashlib.sha256(query.read_bytes()).hexdigest(), report["query_sha256"].values())
            self.assertNotIn("Rust compiler", str(report["trust"]))

    def test_single_file_proof(self):
        reviewed = "fn keep(x:u8)->u8 requires x>=254; ensures result==x; {x}"
        self.trusted.write_text(reviewed)
        env = self.direct_env()
        for path in ("", env["PATH"]):
            tool = self.tool
            context = dict(cwd=self.work, env=dict(env, PATH=path))
            args = (tool, "prove", self.source, "--baseline", self.trusted, "--json")
            for body, expression in [("x", None), ("x+1-1", "x+1"),
                                     ("if x==255 {0} else {x}", "result==x"), ("x+0", None)]:
                candidate = reviewed.replace("{x}", "{" + body + "}")
                self.source.write_text(candidate)
                result = run(*args, **context)
                self.assertEqual(result.returncode, 1 if expression else 0, result)
                report = json.loads(result.stdout)
                if expression:
                    error, = report["diagnostics"]
                    self.assertEqual(error["counterexample"], {"x": "255"})
                    self.assertEqual(error["expression"], expression)
                    self.assertEqual(error["start"], candidate.index(expression))
                else:
                    self.assertEqual((report["status"], report["diagnostics"], report["solver_checks"]),
                                     ("passed", [], 2))
                    self.assertEqual(report["source_sha256"], hashlib.sha256(candidate.encode()).hexdigest())
                    self.assertEqual(report["baseline_sha256"], hashlib.sha256(reviewed.encode()).hexdigest())
            self.source.write_text(reviewed.replace("result==x", "true").replace("{x}", "{0}"))
            changed = run(*args, **context)
            self.assertEqual(changed.returncode, 1)
            self.assertIn("contract or test changed", json.loads(changed.stdout)["diagnostics"][0]["message"])
            self.assertEqual(self.trusted.read_text(), reviewed)
            self.assertEqual(run(tool, "prove", self.source, "--baseline", self.source,
                                 **context).returncode, 2)
            self.source.write_text("fn empty(x:u8)->u8 requires x!=x; {x}")
            rejected = run(tool, "prove", self.source, "--json", **context)
            self.assertEqual(rejected.returncode, 1)
            error, = json.loads(rejected.stdout)["diagnostics"]
            self.assertIn("admission", error["message"])
            self.assertNotIn("counterexample", error)
            failed = run(tool, "prove", ROOT / "examples/broken.gilt", **context)
            self.assertEqual(failed.returncode, 1)
            self.assertIn("bytes 58..65: (x + 1)", failed.stderr)
            self.assertIn("x=255", failed.stderr)

    def test_proof_without_pidfd(self):
        shim = self.work / "kernel.so"
        run(os.getenv("CC", "gcc"), "-shared", "-fPIC", "-x", "c", "-", "-o", shim,
            input="#include <errno.h>\nint pidfd_open(int p, unsigned f) { errno = ENOSYS; return -1; }",
            check=True)
        self.source.write_text("fn keep(x:u8)->u8 {x}")
        result = run(self.tool, "prove", self.source, "--json",
                     env=dict(self.direct_env(), LD_PRELOAD=str(shim)))
        self.assertEqual(result.returncode, 2)
        report = json.loads(result.stdout)
        self.assertEqual(report["status"], "incomplete")
        self.assertIn("pidfd_open", report["diagnostics"][0]["message"])
        self.trusted.write_text("fn keep(x:u8)->u8 ensures result==x; {x}")
        result = run(self.tool, "prove", self.source,
                     "--baseline", self.trusted, "--json", env=dict(os.environ, LD_PRELOAD=str(shim)))
        self.assertEqual(result.returncode, 2, result)
        error, = json.loads(result.stdout)["diagnostics"]
        self.assertIn("pidfd_open", error["message"])
        self.assertIn("hash", error["message"])

    def test_proof_kills_timed_out_model_solver(self):
        self.source.write_text("fn keep(x:u8)->u8 ensures result==x; {if x==255 {0} else {x}}")
        pid = self.work / "pid"
        solver = self.work / "solver"
        solver.write_text(
            '#!/bin/sh\n'
            'if [ "$1" = -version ]; then echo "Z3 version test"; exit 0; fi\n'
            'while read -r line; do\n'
            '  if [ "$line" = "(get-value (x0))" ]; then\n'
            '    echo $$ > "$PID"\n'
            '    exec sleep 20\n'
            '  fi\n'
            'done\n'
            'printf "sat\\nsat\\n"\n')
        solver.chmod(0o700)
        fallback = self.work / "gilt"
        fallback.write_text('#!/bin/sh\necho called >> "$MARKER"\nexit 1\n')
        fallback.chmod(0o700)
        marker = self.work / "invoked"
        env = dict(os.environ, GILT_Z3=str(solver), PID=str(pid), MARKER=str(marker),
                   PATH=f"{self.work}:{os.environ['PATH']}")
        result = run(self.tool, "prove", self.source, "--json", env=env)
        self.assertEqual(result.returncode, 2, result)
        with self.assertRaises(ProcessLookupError):
            os.kill(int(pid.read_text()), 0)
        self.assertFalse(marker.exists())
        report = json.loads(result.stdout)
        self.assertEqual(report["status"], "incomplete")
        error, = report["diagnostics"]
        self.assertEqual(error["code"], "proof-inconclusive")
        self.assertIn("timeout", error["message"])
        self.assertNotIn("counterexample", error)

    def refusal_env(self, env=None):
        fallback = self.work / "gilt"
        fallback.write_text('#!/bin/sh\necho called >> "$MARKER"\nexit 0\n')
        fallback.chmod(0o700)
        marker = self.work / "invoked"
        self.addCleanup(lambda: self.assertFalse(marker.exists()))
        if env is None:
            env = dict(os.environ, PATH=f"{self.work}:{os.environ['PATH']}")
        return dict(env, MARKER=str(marker))

    def hash_refusal_env(self):
        shim = self.work / "path.so"
        run(os.getenv("CC", "gcc"), "-shared", "-fPIC", "-x", "c", "-", "-o", shim,
            input='#include <stdio.h>\n#include <stdlib.h>\n'
                  'size_t confstr(int key, char *buf, size_t n) { return snprintf(buf, n, "%s", getenv("PATH")) + 1; }',
            check=True)
        return dict(self.refusal_env(), PATH=str(self.work), LD_PRELOAD=str(shim),
                    GILT_Z3=shutil.which(os.getenv("GILT_Z3", "z3")))

    def test_build_source_proof_hash_failures(self):
        source, baseline, _, _, _ = self.boolean_certificate()
        self.source.write_text(source.replace("{ !x }", "{ x }"))
        env = self.hash_refusal_env()
        unknown = self.work / "unknown"
        unknown.write_text('#!/bin/sh\nif [ "$1" = -version ]; then echo "Z3 version fixture"; exit; fi\n'
                           '/bin/cat >/dev/null\nprintf "sat\\nunknown\\n"\n')
        unknown.chmod(0o700)
        for exit_code, code in [(None, "missing-dependency"), (124, "proof-incomplete"), (1, "incomplete")]:
            if exit_code:
                write_exit_tool(self.work / "sha256sum", exit_code)
            for solver in (env["GILT_Z3"], str(unknown)):
                with self.subTest(solver=solver, code=code):
                    result = run(self.tool, "build", self.source, "--baseline", baseline, "--backend", "direct",
                                 "--out", self.out, "--json", env=dict(env, GILT_Z3=solver))
                    self.assertEqual(result.returncode, 2, result)
                    report = json.loads(result.stdout)
                    self.assertEqual(report["status"], "incomplete", report)
                    self.assertEqual(report["source_proof"]["status"], "incomplete")
                    self.assertEqual(report["certificate_replay"], "not-run")
                    issue, = report["source_proof"]["diagnostics"]
                    self.assertEqual(issue["code"], code)
                    self.assertIn("sha256sum", issue["message"])
                    self.assertFalse(self.out.exists())

    def test_replay_hash_failures(self):
        _, baseline, producer, _, proof = self.boolean_certificate()
        certificate = self.work / "proof.json"
        certificate.write_text(json.dumps(proof))
        env = dict(self.hash_refusal_env(), GILT_REPLAY_PRODUCER_SHA256=producer)
        replay = ("obligation", self.source, "--function", "flip", "--baseline", baseline, "--replay", certificate)
        build = ("build", self.source, "--baseline", baseline, "--require-replay", certificate, "--out", self.out)
        for exit_code, status, code in [(None, "incomplete", "missing-dependency"),
                                        (124, "incomplete", "proof-incomplete"), (1, "failed", None)]:
            if exit_code:
                write_exit_tool(self.work / "sha256sum", exit_code)
            for args in (replay, build):
                with self.subTest(args=args, code=code):
                    result = run(self.tool, *args, "--json", env=env)
                    self.assertEqual(result.returncode, 1, result)
                    report = json.loads(result.stdout)
                    if args == build:
                        self.assertEqual(report["status"], status)
                        self.assertEqual(report["source_proof"]["status"], "passed")
                        self.assertEqual(report["certificate_replay"], "failed")
                        self.assertNotIn("code", report)
                        report = report["replay"]
                    self.assertEqual(report["status"], status)
                    self.assertEqual(report["certificate_replay"], "failed")
                    if code:
                        self.assertEqual(report["code"], code)
                        self.assertIn("sha256sum", report["error"])
                    else:
                        self.assertNotIn("code", report)
                        self.assertIn("cannot read or check replay inputs", report["error"])
                    if args == replay and code:
                        human = run(self.tool, *args, env=env)
                        self.assertEqual(human.returncode, 1, human)
                        self.assertIn(f"incomplete [{code}]", human.stderr)
                    self.assertFalse(self.out.exists())

    def test_hash_dependency_refusals(self):
        _, baseline, _, _, _ = self.boolean_certificate()
        env = self.hash_refusal_env()
        build = ("build", self.source, "--baseline", baseline, "--backend", "direct", "--out", self.out)
        for exit_code, code in [(None, "missing-dependency"), (124, "proof-incomplete"), (1, "incomplete")]:
            if exit_code:
                write_exit_tool(self.work / "sha256sum", exit_code)
            for args in (("prove", self.source), build):
                with self.subTest(args=args, code=code):
                    result = run(self.tool, *args, "--json", env=env)
                    self.assertEqual(result.returncode, 2, result)
                    report = json.loads(result.stdout)
                    if args == build:
                        self.assertEqual(report["source_proof"]["status"], "passed")
                        self.assertEqual(report["certificate_replay"], "not-run")
                        if exit_code == 1:
                            self.assertEqual(report["status"], "failed")
                            self.assertNotIn("code", report)
                            self.assertIn("cannot hash build artifacts", report["error"])
                        else:
                            self.assertEqual(report["status"], "incomplete")
                            self.assertEqual(report["code"], code)
                            self.assertIn("sha256sum", report["error"])
                    else:
                        self.assertEqual(report["status"], "incomplete")
                        issue, = report["diagnostics"]
                        self.assertEqual(issue["code"], code)
                        self.assertIn("sha256sum", issue["message"])
                    self.assertFalse(self.out.exists())

    def test_unsupported_replay_function(self):
        _, _, producer, _, proof = self.boolean_certificate()
        certificate = self.work / "proof.json"
        certificate.write_text(json.dumps(proof))
        self.source.write_text("fn keep(x:u8)->u8 ensures result==x; {x}")
        baseline = self.work / "keep.json"
        run(self.tool, "baseline", self.source, "--out", baseline, check=True)
        env = dict(self.refusal_env(), GILT_REPLAY_PRODUCER_SHA256=producer)
        for args in [("obligation", self.source, "--function", "keep", "--replay", certificate),
                     ("build", self.source, "--require-replay", certificate, "--out", self.out)]:
            result = run(self.tool, *args, "--baseline", baseline, "--json", env=env)
            self.assertEqual(result.returncode, 1, result)
            report = json.loads(result.stdout)
            self.assertEqual(report["status"], "invalid")
            replay = report.get("replay", report)
            self.assertEqual(replay["status"], "invalid")
            self.assertEqual(replay["code"], "unsupported-proof")
            self.assertEqual(replay["certificate_replay"], "failed")
            self.assertFalse(self.out.exists())

    def test_mixed_inline_outcomes(self):
        self.source.write_text("fn first(x:u8)->u8 ensures result==x; {if x==255 {0} else {x}}\n"
                               "fn second(y:u8)->u8 ensures result==y; {y}")
        self.trusted.write_bytes(self.source.read_bytes())
        solver = self.work / "solver"
        solver.write_text('#!/bin/sh\nif [ "$1" = -version ]; then echo "Z3 version test"; exit; fi\n'
                          'if grep -q "(get-value (x0))"; then printf "sat\\nsat\\n((x0 255))\\n"; '
                          'else printf "sat\\nsat\\nsat\\nunknown\\n"; fi\n')
        solver.chmod(0o700)
        env = dict(self.refusal_env(), GILT_Z3=str(solver))
        for args in [("prove", self.source), ("build", self.source, "--baseline", self.trusted, "--out", self.out)]:
            result = run(self.tool, *args, "--json", env=env)
            self.assertEqual(result.returncode, 2, result)
            report = json.loads(result.stdout)
            self.assertEqual(report["status"], "incomplete")
            proof = report.get("source_proof", report)
            self.assertEqual(proof["status"], "incomplete")
            self.assertEqual([(f["name"], f["status"]) for f in proof["functions"]],
                             [("first", "failed"), ("second", "inconclusive")])
            failed, unresolved = proof["diagnostics"]
            self.assertEqual(failed["counterexample"], {"x": "255"})
            self.assertEqual(unresolved["code"], "proof-inconclusive")
            self.assertNotIn("counterexample", unresolved)
            self.assertFalse(self.out.exists())

    def test_unsupported_translation_keeps_checker_evidence(self):
        source = "fn echo(x:bool)->bool ensures result==x; {x}"
        self.trusted.write_text(source)
        self.source.write_text(source)
        evidence = {"inputs_checked": 0, "source_sha256": hashlib.sha256(source.encode()).hexdigest(),
                    "translation_validation": "unsupported"}
        checker = self.work / "checker"
        checker.write_text(f"#!/bin/sh\necho '{json.dumps(evidence, separators=(',', ':'))}'\nexit 1\n")
        checker.chmod(0o700)
        env = dict(self.refusal_env(), GILT_TRANSLATION_CHECKER=str(checker))
        flags = ("--backend", "direct", "--require-translation-validation")
        human = self.build(flags, env=env)
        self.assertEqual(human.returncode, 2, human)
        self.assertEqual(len(human.stderr.splitlines()), 2, human)
        reason, details = human.stderr.splitlines()
        self.assertIn("invalid [unsupported-proof]", reason)
        self.assertIn("u8", reason)
        self.assertEqual(json.loads(details), evidence)
        result = self.build((*flags, "--json"), env=env)
        self.assertEqual(result.returncode, 2, result)
        report = json.loads(result.stdout)
        self.assertEqual(report["status"], "invalid")
        self.assertEqual(report["code"], "unsupported-proof")
        self.assertEqual(report["translation_validation"], "unsupported")
        self.assertEqual(json.loads(report["checker_output"]), evidence)
        self.assertFalse(report["executables_validated"])
        self.assertFalse(self.out.exists())
        for text, expected in [
            (json.dumps(dict(reversed(evidence.items())), indent=2), "unsupported"),
            (json.dumps(evidence | {"reason": "first\nsecond\tline"}), "unsupported"),
            (json.dumps(evidence | {"reason": "café 📦"}, ensure_ascii=False), "unsupported"),
            (json.dumps(evidence | {"reason": "café 📦"}), "unsupported"),
            ('{"translation_validation" : "unsupported", "details": [null, {"x": 1}]}', "unsupported"),
            ('{bad,"translation_validation":"unsupported"}', "failed"),
            ('{"translation_validation":"failed","translation_validation":"unsupported"}', "failed"),
            ('{"inputs_checked":1,"translation_validation":"unsupported","inputs_checked":0}', "failed"),
            (r'{"translation_validation":"unsupported","inputs_checked":0,"inputs\u005fchecked":0}', "failed"),
            (r'{"translation_validation":"unsupported","📦":0,"\ud83d\udce6":1}', "failed"),
            (r'{"translation_validation":"unsupported","\n":0,"\t":1," ":2,"\r":3,"\b":4,"\f":5}', "unsupported"),
            (r'{"translation_validation":"unsupported","a\u0000b":0,"a":1,"a b":2}', "unsupported"),
            (r'{"translation_validation":"unsupported","a\u0000b":0,"a\u0000b":1}', "failed"),
            (r'{"translation_validation":"unsupported","nested":{"\n":0,"\u000a":1}}', "failed"),
            (r'{"translation_validation":"unsupported","\ud83d\udce6":0,"\ud83d\udce7":1}', "unsupported"),
            (r'{"translation_validation":"unsupported","\udc00":0}', "failed"),
            (r'{"translation_validation":"unsupported","\ud800\u0041":0}', "failed"),
            (json.dumps(evidence | dict.fromkeys(range(128 - len(evidence)))), "unsupported"),
            (json.dumps(evidence | dict.fromkeys(range(129 - len(evidence)))), "failed"),
            (json.dumps(evidence | {"inputs_checked": 1}), "failed"),
            (json.dumps(evidence | {"inputs_checked": "0"}), "failed"),
            (json.dumps(evidence | {"inputs_checked": 0.1}), "failed"),
            (r'{"translation\u005fvalidation":"unsupp\u006frted","inputs_checked" : 0}', "unsupported"),
            (r'{"translation_validation":"unsupported","reason":"\ud800"}', "failed"),
            ('{"nested":{"translation_validation":"unsupported"}}', "failed"),
            ('{"translation_validation":"unsupported"} garbage', "failed"),
        ]:
            with self.subTest(text=text):
                checker.write_text(f"#!/bin/sh\ncat <<'EOF'\n{text}\nEOF\nexit 1\n")
                result = self.build((*flags, "--json"), env=env)
                self.assertEqual(result.returncode, 2, result)
                report = json.loads(result.stdout)
                self.assertEqual(report["translation_validation"], expected)
                self.assertEqual(report["status"], "invalid" if expected == "unsupported" else "failed")
                if expected == "unsupported":
                    self.assertEqual(json.loads(report["checker_output"]), json.loads(text))
                self.assertFalse(report["executables_validated"])
                self.assertFalse(self.out.exists())

    def test_content_proof_does_not_fall_back_to_length(self):
        self.source.write_text("fn keep(x:string)->string ensures result==x; {x}")
        args = (self.tool, "prove", self.source)
        env = dict(self.refusal_env(), GILT_Z3="/missing")
        result = run(*args, "--json", env=env)
        self.assertEqual(result.returncode, 2, result)
        report = json.loads(result.stdout)
        self.assertEqual(report["status"], "invalid")
        issue, = report["diagnostics"]
        self.assertEqual(issue["code"], "unsupported-proof")
        self.assertEqual(issue["expression"], "result==x")
        self.assertIn("string lengths or bounds", issue["message"])
        human = run(*args, env=env)
        self.assertIn("invalid [unsupported-proof]", human.stderr)
        self.trusted.write_bytes(self.source.read_bytes())
        build = self.build(("--json",), env=env)
        self.assertEqual(build.returncode, 2, build)
        report = json.loads(build.stdout)
        self.assertEqual(report["status"], "invalid")
        self.assertEqual(report["source_proof"]["status"], "invalid")
        self.assertFalse(self.out.exists())
        self.source.write_text("fn keep(x:string)->string ensures result.scalar_count==x.scalar_count; {x}")
        success = run(*args, "--json", check=True)
        self.assertEqual(json.loads(success.stdout)["status"], "passed")

    def test_incomplete_build_reports_missing_dependency(self):
        self.source.write_text("fn keep(x:u8)->u8 ensures result==x; {x}")
        self.trusted.write_bytes(self.source.read_bytes())
        args = (self.tool, "build", self.source, "--baseline", self.trusted, "--out", self.out)
        context = self.refusal_env()
        for key in ("GILT_Z3", "CC"):
            env = dict(context, **{key: "/missing"})
            with self.subTest(key=key):
                result = run(*args, "--json", env=env)
                self.assertEqual(result.returncode, 2, result)
                report = json.loads(result.stdout)
                self.assertEqual(report["status"], "incomplete")
                if key == "GILT_Z3":
                    proof = report["source_proof"]
                    self.assertEqual(proof["status"], "incomplete")
                    issue, = proof["diagnostics"]
                else:
                    self.assertEqual(report["source_proof"]["status"], "passed")
                    issue = report
                self.assertEqual(issue["code"], "missing-dependency")
                self.assertIn(key, issue.get("message") or issue["error"])
                human = run(*args, env=env)
                self.assertEqual(human.returncode, 2, human)
                self.assertIn("incomplete [missing-dependency]", human.stderr)
                self.assertFalse(self.out.exists())

    def test_project_solver_timeout_preserves_output(self):
        run(self.tool, "init", cwd=self.work, check=True)
        solver = self.work / "solver"
        solver.write_text('#!/bin/sh\nif [ "$1" = -version ]; then echo "Z3 version fixture"; exit; fi\n'
                          'cat >/dev/null\nexit 124\n')
        solver.chmod(0o700)
        env = dict(os.environ, GILT_Z3=str(solver))
        self.out.mkdir()
        marker = self.out / "program"
        marker.write_text("prior")
        for args in [("verify", "--jsonl"), ("build", "--source", "src/main.gilt", "--out", self.out, "--json")]:
            result = run(self.tool, *args, cwd=self.work, env=env)
            self.assertEqual(result.returncode, 3, result)
            if "--jsonl" in args:
                *events, summary = map(json.loads, result.stdout.splitlines())
                rows = [event["result"] for event in events]
            else:
                summary = json.loads(result.stdout)
                rows = summary["results"]
            self.assertEqual((summary["event"], summary["status"], summary["exit"]), ("summary", "incomplete", 3))
            issue, = [row["diagnostic"] for row in rows if "diagnostic" in row]
            self.assertEqual(issue["code"], "proof-inconclusive")
            self.assertIn("timeout", issue["message"])
            self.assertIsNone(issue.get("counterexample"))
            self.assertEqual(list(self.out.iterdir()), [marker])
            self.assertEqual(marker.read_text(), "prior")

    def test_project_proof_scope_is_exact(self):
        run(self.tool, "init", cwd=self.work, check=True)
        path = self.work / "gilt.json"
        manifest = json.loads(path.read_text())
        for policy in ("total", "stronger-required", "required-extra"):
            manifest["verify"]["proof"] = policy
            path.write_text(json.dumps(manifest))
            result = run(self.tool, "verify", "--json", cwd=self.work, env=dict(os.environ, GILT_Z3="/missing"))
            self.assertEqual(result.returncode, 2, result)
            self.assertEqual(result.stderr, "")
            report = json.loads(result.stdout)
            self.assertEqual(report["status"], "invalid")
            self.assertEqual(report["results"][-1]["code"], "unsupported-proof")
            self.assertIn("verify.proof", report["results"][-1]["detail"])
        manifest["sources"] = ["broken.proof"]
        path.write_text(json.dumps(manifest))
        self.assert_legacy_rejected("broken.proof", "verify", "--json")

    def test_project_capability_errors_complete_once(self):
        run(self.tool, "init", cwd=self.work, check=True)
        env = dict(os.environ, GILT_Z3="/missing")
        for args, code, hint, exit_code, status in [
                (("check", "--other"), "unsupported-option", "--help", 2, "invalid"),
                (("check", "--edition", "2"), None, "expected --edition 1", 2, "invalid"),
                (("check", "--cli-version", "99"), None, "expected --cli-version 2", 2, "invalid"),
                (("check", "--cli-version"), None, "--cli-version requires a value", 2, "invalid"),
                (("verify", "--modular"), "unsupported-proof", "verify", 2, "invalid"),
                (("verify",), "missing-dependency", "GILT_Z3", 3, "incomplete")]:
            with self.subTest(args=args):
                for mode in ("--json", "--jsonl"):
                    result = run(self.tool, *args, mode, cwd=self.work, env=env)
                    self.assertEqual(result.returncode, exit_code, result)
                    if mode == "--jsonl":
                        *events, summary = map(json.loads, result.stdout.splitlines())
                        rows = [event["result"] for event in events]
                    else:
                        summary = json.loads(result.stdout)
                        rows = summary["results"]
                    self.assertEqual((summary["event"], summary["status"], summary["exit"]),
                                     ("summary", status, exit_code))
                    self.assertEqual(rows[-1].get("code"), code)
                    self.assertIn(hint, rows[-1]["detail"])
                human = run(self.tool, *args, cwd=self.work, env=env)
                self.assertEqual(human.returncode, exit_code, human)
                if code:
                    self.assertIn(code, human.stdout)
                self.assertIn(hint, human.stdout)
                self.assertTrue(human.stdout.endswith(f"{args[0]}: {status}\n"))

    def test_unsupported_requests_stop_before_proof_or_publication(self):
        self.source.write_text("fn keep(x:u8)->u8 ensures result==x; {x}")
        self.trusted.write_bytes(self.source.read_bytes())
        tool = self.work / "unexpected"
        marker = self.work / "invoked"
        tool.write_text('#!/bin/sh\necho called >> "$MARKER"\nexit 1\n')
        tool.chmod(0o700)
        env = dict(os.environ, GILT_Z3=str(tool), CC=str(tool), MARKER=str(marker))
        build = ("build", self.source, "--baseline", self.trusted, "--out", self.out)
        for args, code, hint in [
                (("nonexistent",), "unsupported-command", "--help"),
                (("prove", self.source, "--other"), "unsupported-option", "prove"),
                (("prove", self.source, "--proof", "total"), "unsupported-proof", "--modular"),
                (("baseline", self.source, "--out", self.out, "--modular"), "unsupported-proof", "--out"),
                (("preview", self.source, "--function", "keep", "--baseline", self.trusted,
                  "--expect", "0" * 64, "--body", "x", "--prove"), "unsupported-proof", "static"),
                (("obligation", self.source, "--function", "keep", "--baseline", self.trusted,
                  "--generate", self.out), "unsupported-proof", "--replay"),
                ((*build, "--target", "both"), "unsupported-target", "--target native"),
                ((*build, "--backend", "unknown"), "unsupported-backend", "--backend c"),
                ((*build, "--emit", "staticlib", "--backend", "c"), "unsupported-backend", "--backend direct"),
                ((*build, "--emit", "object", "--backend", "llvm"), "unsupported-backend", "--backend direct"),
                ((*build, "--target", "web", "--backend", "direct"), "unsupported-backend", "no native backend"),
                ((*build, "--target", "native", "--emit", "module"), "unsupported-emit", "--emit module"),
                ((*build, "--require-translation-validation"), "unsupported-proof", "native direct"),
                ((*build, "--require-replay", "cert", "--replay-timeout-ms", "60001"), "unsupported-limit", "60000"),
                (("runtime", self.source, "--backend", "llvm", "--out", self.out), "unsupported-backend", "--backend c"),
                (("build", "--source", "src/main.gilt", "--out", self.out, "--modular"), "unsupported-proof", "build")]:
            with self.subTest(args=args):
                result = run(self.tool, *args, "--json", env=env)
                self.assertEqual(result.returncode, 2, result)
                report = json.loads(result.stdout)
                self.assertEqual(report["status"], "invalid")
                issue, = report["diagnostics"]
                self.assertEqual(issue["code"], code)
                self.assertIn(hint, issue["message"])
                human = run(self.tool, *args, env=env)
                self.assertEqual(human.returncode, 2, human)
                self.assertIn(f"invalid [{code}]: {issue['message']}", human.stderr)
                self.assertFalse(marker.exists())
                self.assertFalse(self.out.exists())

    def test_solver_cannot_complete_proof(self):
        self.source.write_text("fn keep(x:u8)->u8 ensures result==x; {x}")
        self.trusted.write_bytes(self.source.read_bytes())
        solver = self.work / "solver"
        solver.write_text('#!/bin/sh\nif [ "$1" = -version ]; then echo "Z3 version fixture"; exit; fi\n'
                          'cat >/dev/null\nif [ "$STATUS" = 124 ]; then exit 124; fi\n'
                          'printf "unknown\\n"\nif [ "$INLINE" = yes ]; then echo unsat; fi\n')
        solver.chmod(0o700)
        self.out.mkdir()
        marker = self.out / "program"
        marker.write_text("prior")
        fallback = self.work / "gilt"
        fallback.write_text('#!/bin/sh\necho called >> "$MARKER"\nexit 1\n')
        fallback.chmod(0o700)
        called = self.work / "invoked"
        for args in [("prove", self.source), ("prove", self.source, "--modular"),
                     ("build", self.source, "--baseline", self.trusted, "--out", self.out)]:
            modular = "--modular" in args
            for status, reason in [("124", "timeout"), ("0", "unknown")]:
                env = dict(os.environ, GILT_Z3=str(solver), STATUS=status, INLINE="no" if modular else "yes",
                           PATH=f"{self.work}:{os.environ['PATH']}", CC=str(fallback), MARKER=str(called))
                with self.subTest(args=args, status=status):
                    result = run(self.tool, *args, "--json", env=env)
                    self.assertEqual(result.returncode, 2, result)
                    report = json.loads(result.stdout)
                    proof = report.get("source_proof", report)
                    self.assertEqual(proof["status"], "incomplete")
                    issue, = proof["diagnostics"]
                    self.assertEqual(issue["code"], "incomplete" if modular else "proof-inconclusive")
                    self.assertIn(reason, issue["message"])
                    self.assertNotIn("counterexample", issue)
                    human = run(self.tool, *args, env=env)
                    self.assertEqual(human.returncode, 2, human)
                    self.assertIn(reason, human.stderr)
                    self.assertEqual(marker.read_text(), "prior")
                    self.assertFalse(called.exists())

    def test_single_file_incomplete_proof(self):
        self.source.write_text("fn keep(x:u8)->u8 ensures result==x; {if x==255 {0} else {x}}")
        solver = self.work / "solver"
        solver.write_text(
            "#!/bin/sh\n"
            "if [ \"$1\" = -version ]; then echo 'Z3 version test'; exit 0; fi\n"
            "while read -r line; do\n"
            "  case $line in '(get-value (x0))') printf '%s' \"$MODEL\"; exit 0;; esac\n"
            "done\n"
            "printf '%s' \"$REPLY\"\nexit \"$STATUS\"\n")
        solver.chmod(0o700)
        env = self.direct_env()
        for path in ("", env["PATH"]):
            tool = self.tool
            context = dict(env, PATH=path,
                           GILT_Z3=str(solver), REPLY="sat\nsat\n", STATUS="0",
                           MODEL="sat\nsat\n((x0 255))\n")
            confirmed = run(tool, "prove", self.source, "--json", cwd=self.work, env=context)
            self.assertEqual(confirmed.returncode, 1)
            self.assertEqual(json.loads(confirmed.stdout)["diagnostics"][0]["counterexample"],
                             {"x": "255"})
            for reason, reply, model, status in [
                ("missing", "", "", 0),
                ("solver failed", "", "", 1),
                ("timeout", "sat\nunsat\n", "", 124),
                ("unknown", "sat\nunknown\n", "", 0),
                ("unknown", "unknown\nunsat\n", "", 0),
                ("unexpected", "sat\nunsat", "", 0),
                ("unexpected", "sat\nsat\ngarbage\n", "", 0),
                ("unknown", "sat\nsat\n", "sat\nunknown\n", 0),
                ("confirm", "sat\nsat\n", "bad\nunknown\n", 0),
                ("confirm", "sat\nsat\n", "sat\nunknown\ngarbage\n", 0),
                ("confirm", "sat\nsat\n", "sat\nunknown\n((x0 255))\n", 0),
                ("confirm", "sat\nsat\n", "unsat\nsat\n((x0 255))\n", 0),
                ("confirm", "sat\nsat\n", "sat\nsat\n((x0 254))\n", 0),
                ("confirm", "sat\nsat\n", "sat\nsat\n((x0 255))\nextra\n", 0),
            ]:
                with self.subTest(tool=tool, reason=reason, model=model):
                    broken = dict(context, GILT_Z3="/missing" if reason == "missing" else str(solver),
                                  REPLY=reply, MODEL=model, STATUS=str(status))
                    result = run(tool, "prove", self.source, "--json", cwd=self.work, env=broken)
                    self.assertEqual(result.returncode, 2, result)
                    report = json.loads(result.stdout)
                    self.assertEqual(report["status"], "incomplete")
                    error, = report["diagnostics"]
                    self.assertIn(reason, error["message"])
                    self.assertNotIn("counterexample", error)
                    human = run(tool, "prove", self.source, cwd=self.work, env=broken)
                    self.assertEqual(human.returncode, result.returncode, human)
                    self.assertIn(reason, human.stderr)
                    self.assertNotIn("x=255", human.stderr)
                    if reason in ("missing", "unknown", "solver failed", "timeout"):
                        if reason == "missing":
                            self.assertEqual(error["code"], "missing-dependency")
                        if reason != "missing":
                            self.assertEqual(error["code"], "proof-inconclusive")
                            function, = report["functions"]
                            self.assertEqual(function["status"], "inconclusive")
                            self.assertFalse(function["counterexample_replayed"])
                            if not model:
                                reference = run(self.reference(), "prove", self.source, "--json", env=broken)
                                self.assertEqual(reference.returncode, 1, reference)
                                expected = json.loads(reference.stdout)
                                self.assertEqual(expected["status"], "failed")
                                for key in ("functions", "solver_queries"):
                                    self.assertEqual(report[key], expected[key])

    adjustment = (ROOT / "tests/fixtures/adjust.gilt").read_text()

    def test_installed_signed_adjustment(self):
        self.trusted.write_text(self.adjustment)
        self.source.write_text(self.adjustment)
        checked = run(self.tool, "check", self.source, "--json", check=True)
        self.assertEqual(json.loads(checked.stdout)["functions"][0]["admitted_inputs"], 65536)
        run(self.tool, "prove", self.source, "--baseline", self.trusted, check=True)
        self.build(("--target", "native"), check=True)
        pairs = list(itertools.product(range(-128, 128), repeat=2))
        rows = "".join(f"0 {x} {y}\n" for x, y in pairs)
        result = run(self.out / "program", input=rows, check=True)
        self.assertEqual(list(map(int, result.stdout.splitlines())),
                         [x+y if -128 <= x+y <= 127 else x for x, y in pairs])

    def test_installed_signed_adjustment_replay(self):
        self.trusted.write_text(self.adjustment)
        reference = self.reference()
        snapshot = self.work / "reviewed.json"
        run(reference, "baseline", self.trusted, "--out", snapshot, check=True)
        for guard, lower in (("delta < 0 && reading < -128 - delta", True),
                             ("delta > 0 && reading > 127 - delta", False)):
            bad = self.adjustment.replace(guard, "false")
            expression = "reading + delta"
            start = bad.rindex(expression)
            for tool, baseline in ((reference, snapshot), (self.tool, self.trusted)):
                with self.subTest(tool=tool, guard=guard):
                    self.source.write_text(bad)
                    failed = run(tool, "prove", self.source, "--baseline", baseline, "--json")
                    self.assertEqual(failed.returncode, 1, failed.stderr)
                    report = json.loads(failed.stdout)
                    proof, = report["functions"]
                    self.assertEqual(proof["status"], "failed")
                    self.assertTrue(proof["counterexample_replayed"])
                    error, = report["diagnostics"]
                    self.assertEqual((error["code"], error["start"], error["end"]),
                                     ("arithmetic", start, start + len(expression)))
                    x, y = (int(error["counterexample"][key]) for key in ("reading", "delta"))
                    self.assertTrue(-128 <= x <= 127 and -128 <= y <= 127)
                    self.assertTrue(x + y < -128 if lower else x + y > 127)
                    call = f"adjust({x}, {y})"
                    self.source.write_text(bad + f"test replay {{ {call} == {call} }}\n")
                    replay = run(tool, "samples", self.source)
                    self.assertNotEqual(replay.returncode, 0)
                    self.assertIn("replay", replay.stderr + replay.stdout)

    def test_installed_signed_widths(self):
        declarations = []
        rows = []
        expected = []
        invalid = []
        for bits in (8, 16, 32, 64):
            low, high = -(1 << (bits-1)), (1 << (bits-1))-1
            index = len(declarations)
            declarations.extend([
                f"fn widen{bits}(x: int{bits}) -> i64 {{ convert<i64>(x) }}",
                f"fn narrow{bits}(x: i64) -> i{bits} requires x >= {low} && x <= {high}; "
                f"{{ convert<int{bits}>(x) }}",
                f"fn rem{bits}(x: i{bits}) -> i{bits} {{ x % -1 }}",
                f"fn div{bits}(x: i{bits}) -> i{bits} {{ if x == {low} {{ 0 }} else {{ x / -1 }} }}",
                f"fn positive{bits}(x: i{bits}) -> u{bits} {{ if x < 0 {{ 0 }} else {{ convert<u{bits}>(x) }} }}",
                f"fn signed{bits}(x: uint{bits}) -> i{bits} {{ if x > {high} {{ 0 }} else {{ convert<i{bits}>(x) }} }}",
            ])
            for x in (low, -1, 0, high):
                for offset, result in enumerate((x, x, 0, 0 if x == low else -x, max(x, 0))):
                    rows.append(f"{index+offset} {x}\n")
                    expected.append(result)
            for x in (high, high+1, 2**bits-1):
                rows.append(f"{index+5} {x}\n")
                expected.append(x if x <= high else 0)
            invalid.extend([f"{index} {low-1}\n", f"{index} {high+1}\n"])
        self.trusted.write_text("\n".join(declarations))
        self.source.write_text(self.trusted.read_text())
        self.build(("--target", "native"), check=True)
        result = run(self.out / "program", input="".join(rows), check=True)
        self.assertEqual(list(map(int, result.stdout.splitlines())), expected)
        for row in invalid:
            rejected = run(self.out / "program", input=row)
            self.assertEqual((rejected.returncode, rejected.stdout), (4, ""))

    def test_check_preserves_signed_counterexample_after_call(self):
        self.source.write_text("fn f(x:i8)->i8 {-x}\nfn g()->i8 {f(0)}\n")
        failed = run(self.tool, "check", self.source, "--json")
        self.assertEqual(failed.returncode, 1, failed.stderr)
        error, = json.loads(failed.stdout)["diagnostics"]
        self.assertEqual(error["counterexample"], {"x": -128})

    def test_check_preserves_conversion_operand_after_call(self):
        self.source.write_text("fn f(x:i8)->u8 {convert<u8>(x)}\nfn g()->u8 {f(0)}\n")
        failed = run(self.tool, "check", self.source, "--json")
        self.assertEqual(failed.returncode, 1, failed.stderr)
        error, = json.loads(failed.stdout)["diagnostics"]
        self.assertEqual(error["counterexample"], {"x": -128})
        self.assertEqual(error["message"], "cannot convert -128 to `u8`: expected 0 to 255")

    def test_check_preserves_dividend_after_calls(self):
        for op in ("/", "%"):
            with self.subTest(op=op):
                self.source.write_text(f"fn f(x:i8)->i8 {{x {op} 0}}\n"
                                       "fn g(y:i8)->i8 {f(y + 1)}\nfn h()->i8 {g(0)}\n"
                                       "fn last()->i8 {f(0)}\n")
                failed = run(self.tool, "check", self.source, "--json")
                self.assertEqual(failed.returncode, 1, failed.stderr)
                errors = json.loads(failed.stdout)["diagnostics"]
                self.assertEqual([e["counterexample"] for e in errors],
                                 [{"x": -128}, {"y": -128}, {}, {}])
                self.assertEqual([e["message"] for e in errors],
                                 [f"the divisor in `{x} {op} 0` is zero"
                                  for x in (-128, -127, 1, 0)])

    def test_check_u32_overflow(self):
        self.source.write_text("fn f()->u32 {4294967295 + 1}\n")
        failed = run(self.tool, "check", self.source, "--json")
        self.assertEqual(failed.returncode, 1, failed.stderr)
        error, = json.loads(failed.stdout)["diagnostics"]
        self.assertIn("4294967296, but `u32` can only hold values from 0 to 4294967295",
                      error["message"])

    def test_native_signed_traps_outside_preconditions(self):
        declarations = []
        endpoints = []
        for bits in (8, 16, 32, 64):
            low = -(1 << (bits-1))
            for name, result, guard, body in (
                ("neg", "i", f"x != {low}", "-x"),
                ("div", "i", f"x != {low}", "x / -1"),
                ("unsigned", "u", "x >= 0", f"convert<u{bits}>(x)"),
            ):
                declarations.append(f"fn {name}{bits}(x:i{bits})->{result}{bits} "
                                    f"requires {guard}; {{ {body} }}")
                endpoints.append(low)
        self.trusted.write_text("\n".join(declarations))
        self.source.write_text(self.trusted.read_text())
        self.build(("--target", "native"), check=True)
        program = self.out / "program"
        for index, low in enumerate(endpoints):
            with self.subTest(function=declarations[index]):
                self.assertEqual(run(program, input=f"{index} 0\n", check=True).stdout, "0\n")
                trapped = run(program, input=f"{index} {low}\n")
                self.assertIn(trapped.returncode, (-signal.SIGILL, -signal.SIGTRAP))
                self.assertEqual(trapped.stdout, "")

    def test_installed_signed_traps(self):
        for bits in (8, 16, 32, 64):
            low = -(1 << (bits-1))
            for expression in ("-x", "x / -1", f"convert<u{bits}>(x)"):
                with self.subTest(bits=bits, expression=expression):
                    result = "u" if expression.startswith("convert") else "i"
                    source = (f"fn cold(x: i{bits}) -> {result}{bits} requires x == {low}; "
                              f"{{ {expression} }}\n")
                    self.source.write_text(source)
                    failed = run(self.tool, "prove", self.source, "--json")
                    self.assertEqual(failed.returncode, 1, failed.stdout)
                    report = json.loads(failed.stdout)
                    self.assertTrue(report["functions"][0]["counterexample_replayed"])
                    error, = report["diagnostics"]
                    self.assertEqual(error["code"], "conversion-range" if result == "u" else "arithmetic")
                    self.assertEqual(error["expression"], expression)
                    self.assertEqual(int(error["counterexample"]["x"]), low)
                    self.source.write_text(source + f"test endpoint {{ cold({low}) == cold({low}) }}\n")
                    replay = run(self.tool, "samples", self.source)
                    self.assertNotEqual(replay.returncode, 0)
                    self.assertIn("endpoint", replay.stderr)

    def test_scalar_alias_layouts(self):
        types = (("byte", "u8", 0, 255), ("uint8", "u8", 0, 255),
                 ("uint16", "u16", 0, 65535), ("uint32", "u32", 0, 4294967295),
                 ("uint64", "u64", 0, 18446744073709551615),
                 ("int8", "i8", -128, 127), ("int16", "i16", -32768, 32767),
                 ("int32", "i32", -2147483648, 2147483647),
                 ("int64", "i64", -9223372036854775808, 9223372036854775807))
        declarations = []
        expected = {}
        for alias, width, low, high in types:
            name = f"keep_{alias}"
            declarations.append(f"fn {name}(x:{alias})->{width} {{x}}")
            declarations.append(f"test bounds_{alias} {{{name}({low})=={low} && {name}({high})=={high}}}")
            expected[name] = {"parameters": [["x", width]], "returns": width, "requires": [], "ensures": []}
        self.source.write_text("\n".join(declarations))
        snapshot = self.work / "widths.json"
        run(self.tool, "baseline", self.source, "--out", snapshot, check=True)
        self.assertEqual(json.loads(snapshot.read_text())["functions"], expected)
        run(self.tool, "fmt", self.source, check=True)
        for alias, width, _, _ in types:
            self.assertIn(f"fn keep_{alias}(x: {width}) -> {width}", self.source.read_text())
        run(self.tool, "samples", self.source, check=True)
        run(self.tool, "prove", self.source, "--baseline", snapshot, check=True)
        for invalid, code, expression in (("fn bad(x:int)->int {x}", "syntax", "int"),
                                          ("fn bad(x:u8)->i8 {x}", "type", "x"),
                                          ("fn bad(x:u16)->u32 {x+1}", "type", "x+1"),
                                          ("test default {256==256}", "type", "256")):
            self.source.write_text(invalid)
            failed = run(self.tool, "test", self.source, "--json")
            self.assertEqual(failed.returncode, 1, invalid)
            error, = json.loads(failed.stdout)["diagnostics"]
            self.assertEqual((error["code"], invalid[error["start"]:error["end"]]), (code, expression))

    def test_scalar_conversion_literals(self):
        self.source.write_text("""fn low()->int16 {convert<int16>(-32768)}
fn high()->uint32 {convert<uint32>(4294967294 + 1)}
test bounds {low() == -32768 && high() == 4294967295 && convert<uint16>(256) == 256}
""")
        run(self.tool, "fmt", self.source, check=True)
        self.assertIn("convert<i16>(-32768)", self.source.read_text())
        run(self.tool, "test", self.source, "--json", check=True)
        run(self.tool, "prove", self.source, check=True)
        for expression in ("convert<i16>(32768)", "convert<i16>(-32769)", "convert<i16>(true)"):
            self.source.write_text(f"fn bad()->i16 {{if false {{{expression}}} else {{0}}}}")
            failed = run(self.tool, "test", self.source, "--json")
            self.assertEqual(failed.returncode, 1, failed)
            error, = json.loads(failed.stdout)["diagnostics"]
            self.assertEqual(error["code"], "type")
            self.assertIn(self.source.read_text()[error["start"]:error["end"]], expression)

    def test_scalar_contract_conversion(self):
        source = """fn offset(x:int8)->byte ensures convert<int16>(result)==x+128; {
    convert<uint8>(convert<int16>(x)+128)
}
test endpoints {offset(-128)==0 && offset(127)==255}
"""
        self.source.write_text(source)
        snapshot = self.work / "offset.json"
        run(self.tool, "baseline", self.source, "--out", snapshot, check=True)
        self.assertEqual(json.loads(snapshot.read_text())["functions"], {
            "offset": {"parameters": [["x", "i8"]], "returns": "u8", "requires": [],
                       "ensures": ["(convert<i16>(result) == (x + 128))"]}})
        run(self.tool, "fmt", self.source, check=True)
        run(self.tool, "prove", self.source, "--baseline", snapshot, check=True)
        report = json.loads(run(self.tool, "test", self.source, "--json", check=True).stdout)
        self.assertEqual(report["functions"], [
            {"name": "offset", "status": "verified", "admitted_inputs": 256, "total_inputs": 256}])
        self.assertEqual(report["tests_passed"], 1)

    def test_scalar_boundary_diagnostics(self):
        for statement, expression, code in (
                ("{x+1}", "x+1", "arithmetic"),
                ("ensures convert<int8>(x+1)==x+1; {x}", "convert<int8>(x+1)", "conversion-range")):
            source = f"fn f(x:int8)->i8 {statement}"
            self.source.write_text(source)
            for command in ("check", "prove"):
                with self.subTest(command=command, expression=expression):
                    failed = run(self.tool, command, self.source, "--json")
                    self.assertEqual(failed.returncode, 1, failed)
                    report = json.loads(failed.stdout)
                    error, = report["diagnostics"]
                    self.assertEqual(error["code"], code)
                    self.assertEqual(source[error["start"]:error["end"]], expression)
                    self.assertEqual(int(error["counterexample"]["x"]), 127)
                    if command == "prove":
                        self.assertTrue(report["functions"][0]["counterexample_replayed"])
                    else:
                        self.assertEqual(report["functions"][0]["admitted_inputs"], 256)
            self.source.write_text(source + "\ntest endpoint {f(127)==127}\n")
            failed = run(self.tool, "samples", self.source)
            self.assertNotEqual(failed.returncode, 0)
            self.assertIn("endpoint", failed.stdout + failed.stderr)

    def test_installed_signed_literals(self):
        for bits in (8, 16, 32, 64):
            low = -(1 << (bits-1))
            for value in (low-1, -low):
                self.source.write_text(f"fn bad() -> i{bits} {{ if false {{ {value} }} else {{ 0 }} }}")
                failed = run(self.tool, "prove", self.source, "--json")
                self.assertEqual(failed.returncode, 2, failed.stdout)
        self.source.write_text("""fn same(x: int8) -> i8 { if x == -128 { x } else { - -x } }
fn quotient(x: i8, y: i8) -> i8 requires y != 0 && (x != -128 || y != -1); { x / y }
fn remainder(x: i8, y: i8) -> i8 requires y != 0; { x % y }
test zero { same(-0) == 0 }
test negative { same(-7) == -7 }
test minimum { remainder(-128, -1) == 0 }
""")
        pairs = ((7, 3, 2, 1), (-7, 3, -2, -1), (7, -3, -2, 1), (-7, -3, 2, -1))
        with self.source.open("a") as source:
            for index, (x, y, q, r) in enumerate(pairs):
                source.write(f"test pair{index} {{ quotient({x}, {y}) == {q} "
                             f"&& remainder({x}, {y}) == {r} }}\n")
        run(self.tool, "fmt", self.source, check=True)
        run(self.tool, "samples", self.source, check=True)

    @unittest.skipUnless(platform.system() == "Linux" and platform.machine() == "x86_64",
                         "requires Linux x86-64")
    def test_installed_packet_length(self):
        guarded = "if length <= 255 { convert<u8>(length) } else { 0 }"
        reviewed = ("fn packet(length: u16) -> u8\n"
                    "    ensures result == if length > 255 { 0 } else { length };\n"
                    f"{{ {guarded} }}\n")
        self.trusted.write_text(reviewed)
        self.source.write_text(reviewed)
        env = self.direct_env()
        env.pop("CC", None)
        checked = run(self.tool, "check", self.source, "--json", env=env, check=True)
        self.assertEqual(json.loads(checked.stdout)["functions"][0]["admitted_inputs"], 65536)
        prove = (self.tool, "prove", self.source, "--baseline", self.trusted, "--json")
        run(*prove, env=env, check=True)
        self.build(("--backend", "direct"), env=env, check=True)
        program = self.out / "program"
        self.assertEqual(run(program, input="0 0\n0 1\n0 254\n0 255\n0 256\n0 65535\n", check=True).stdout,
                         "0\n1\n254\n255\n0\n0\n")
        invalid = run(program, input="0 65536\n")
        self.assertEqual((invalid.returncode, invalid.stdout), (4, ""))

        conversion = "convert<u8>(length)"
        bad = reviewed.replace(guarded, conversion)
        self.source.write_text(bad)
        failed = run(self.tool, "check", self.source, "--json", env=env)
        self.assertEqual(failed.returncode, 1)
        error, = json.loads(failed.stdout)["diagnostics"]
        self.assertEqual(error["counterexample"], {"length": 256})
        self.assertEqual(bad[error["start"]:error["end"]], conversion)
        self.assertIn("u8", error["message"])
        rejected = run(*prove, env=env)
        self.assertEqual(rejected.returncode, 1)
        report = json.loads(rejected.stdout)
        self.assertTrue(report["functions"][0]["counterexample_replayed"])
        witness, = report["diagnostics"]
        self.assertEqual(witness["expression"], conversion)
        self.assertGreater(int(witness["counterexample"]["length"]), 255)
        shutil.rmtree(self.out)
        self.assertNotEqual(self.build(("--backend", "direct"), env=env).returncode, 0)
        self.assertFalse(self.out.exists())
        length = error["counterexample"]["length"]
        self.source.write_text(bad + f"test replay {{ packet({length}) == 0 }}\n")
        replay = run(self.tool, "samples", self.source, env=env)
        self.assertNotEqual(replay.returncode, 0)
        self.assertIn("replay", replay.stderr)
        self.assertEqual(self.trusted.read_text(), reviewed)

    def test_installed_narrowing_requires_a_proof_even_without_postconditions(self):
        self.source.write_text("fn packet(length: uint16) -> byte { convert<byte>(length) }\n")
        failed = run(self.tool, "prove", self.source, "--json")
        self.assertEqual(failed.returncode, 1)
        error, = json.loads(failed.stdout)["diagnostics"]
        self.assertEqual(error["expression"], "convert<byte>(length)")
        self.assertGreater(int(error["counterexample"]["length"]), 255)
        run(self.tool, "fmt", self.source, check=True)
        self.assertIn("fn packet(length: u16) -> u8", self.source.read_text())
        self.assertIn("convert<u8>(length)", self.source.read_text())

    def test_installed_counterexample(self):
        reviewed = (f"fn balance(n:u64)->u64 requires n=={MAX}; "
                    "ensures result<=n; ensures result==n; {n}")
        self.trusted.write_text(reviewed)
        candidate = reviewed.replace("{n}", "{0}")
        self.source.write_text(candidate)
        args = ("prove", self.source, "--baseline", self.trusted)
        failed = run(self.tool, *args, "--json")
        self.assertEqual(failed.returncode, 1)
        error, = json.loads(failed.stdout)["diagnostics"]
        self.assertEqual(error["source"], str(self.source))
        self.assertEqual(error["function"], "balance")
        self.assertEqual(error["counterexample"], {"n": str(MAX)})
        start = candidate.index("result==n")
        self.assertEqual((error["start"], error["end"], error["expression"]),
                         (start, start+9, "result==n"))
        human = run(self.tool, *args)
        self.assertIn(f"n={MAX}", human.stderr)
        self.assertIn(f"bytes {start}..{start+9}: result==n", human.stderr)
        value = error["counterexample"]["n"]
        self.source.write_text(candidate + f" test replay {{ balance({value})=={value} }}")
        replay = run(self.tool, "samples", self.source)
        self.assertNotEqual(replay.returncode, 0)
        self.assertIn("replay", replay.stderr)
        self.assertEqual(self.trusted.read_text(), reviewed)

    def test_trust_and_counterexample(self):
        text = "fn inc(x:u8)->u8 ensures result==x; { x } test zero { inc(0)==0 }"
        self.trusted.write_text(text)
        for edit in [text.replace("result==x", "true"), text.replace("inc(0)==0", "true")]:
            self.source.write_text(edit)
            self.assertIn("contract or test changed", self.build().stderr)
        self.source.write_text(text.replace("{ x }", "{ x+1 }"))
        self.assertNotEqual(self.build().returncode, 0)
        self.assertFalse(self.out.exists())
        result = run(self.tool, "prove", ROOT / "examples/broken.gilt")
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("x0 255", result.stderr)
        self.source.write_text(text.replace("{ x }", "{ x+0 }"))
        solver = self.work / "solver"
        solver.write_text("#!/bin/sh\n"
                          "if [ \"$1\" = -version ]; then echo 'Z3 version test'; exit 0; fi\n"
                          "cat >/dev/null\nprintf 'sat\\nunknown\\nunsat\\n'\n")
        solver.chmod(0o700)
        result = self.build(env={**os.environ, "GILT_Z3": str(solver)})
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("unknown", result.stderr)
        self.assertFalse(self.out.exists())
        self.build(check=True)

    def test_full_width_transfer(self):
        self.trusted.write_bytes((ROOT / "examples/transfer.gilt").read_bytes())
        self.source.write_bytes(self.trusted.read_bytes())
        self.build(TARGETS, check=True)
        self.check_transfer(self.out)

    def reference(self):
        if "GILT_REFERENCE" in os.environ:
            return Path(os.environ["GILT_REFERENCE"]).resolve()
        binary = Path(os.environ.get("CARGO_TARGET_DIR", ROOT / "target")) / "debug/gilt"
        if not binary.is_file():
            self.skipTest("build the reference with cargo build --locked --bin gilt")
        return binary.resolve()

    def test_replay_verified_builds(self):
        reference = self.reference()
        command = (sys.executable, ROOT / "scripts/check_reference.py", reference, self.tool)
        record = self.work / "record.json"
        run(*command, "--record-gates", record, check=True, timeout=240)
        replay = (*command, "--replay-gates", record)
        run(*replay, check=True, timeout=240)
        original = record.read_bytes()
        with patch.object(sys, "path", [str(ROOT / "scripts"), *sys.path]):
            import check_reference

        fresh = json.loads(original)
        for option, status in (("--require-translation-validation", "passed"), ("--require-replay FILE", "not-run")):
            step = dict(check_reference.cases(check_reference.digest(reference)))["build FILE " + option][-1]
            row, = check_reference.workflows.observe(self.tool, [step], "installed", reference)
            self.assertTrue(check_reference.workflows.matches([row], [step]), row)
            for key, value in (("translation_validation", "failed"), ("compiler_sha256", "0" * 64)):
                with self.subTest(option=option, key=key):
                    changed = dict(row, manifest=row["manifest"] | {key: value})
                    self.assertFalse(check_reference.workflows.matches([changed], [step]))
                    self.assertEqual(fresh["installed"][step.outcome][key], row["manifest"][key])
            self.assertEqual(row["manifest"]["translation_validation"], status)
        stage = self.work / "stage"
        shutil.copytree(self.tool.parent, stage)
        for component in ("imperative", "named", "modular"):
            path = stage / component
            data = path.read_bytes()
            path.write_bytes(data + b"\0")
            with self.subTest(component=component), self.assertRaisesRegex(ValueError, "stage_sha256"):
                check_reference.check_record(dict(fresh, stage_sha256=check_reference.installation_digest(stage)), record)
            path.write_bytes(data)
        for case, key, value in (
            ("translation", "program_sha256", "0" * 64),
            ("translation", "source_sha256", "0" * 64),
            ("translation", "baseline_sha256", "0" * 64),
            ("translation", "inputs_checked", 255),
            ("translation", "output", "0\n" * 256),
            ("replay", "certificate_sha256", "0" * 64),
            ("replay", "output", "0\n0\n"),
        ):
            with self.subTest(case=case, key=key):
                altered = json.loads(original)
                altered["installed"][case][key] = value
                record.write_text(json.dumps(altered))
                with self.assertRaisesRegex(ValueError, f"installed.{case}.{key}"):
                    check_reference.check_record(fresh, record)
        result = run(*replay, timeout=240)
        self.assertEqual(result.returncode, 1, result)
        self.assertIn("installed.replay.output", result.stderr)

    def test_translation_execution_disagrees_with_passing_checks(self):
        reference = self.reference()
        with patch.object(sys, "path", [str(ROOT / "scripts"), *sys.path]):
            import check_reference
            from installed_builds import stage_digest

        name = "build FILE --require-translation-validation"
        step = dict(check_reference.cases(check_reference.digest(reference)))[name][-1]
        stage = shutil.copytree(self.tool.parent, self.work / "stage")
        faulty = stage / "faulty"
        faulty.write_text(f"""#!{sys.executable}
import hashlib, json, subprocess, sys
from pathlib import Path
subprocess.run([Path(__file__).with_name("gilt-driver"), *sys.argv[1:]], check=True)
program = Path("app/program")
program.write_text('''#!{sys.executable}
import sys
for line in sys.stdin:
    x = int(line.split()[1])
    y = min(x, 254)
    assert y == min(x, 254)
    print(y)
''')
manifest = Path("app/build.json")
report = json.loads(manifest.read_bytes())
assert report["compiler_sha256"] == {stage_digest(stage)!r}
assert report["translation_validation"] == report["artifacts"][0]["translation_validation"] == "passed"
report["artifacts"][0]["sha256"] = hashlib.sha256(program.read_bytes()).hexdigest()
manifest.write_text(json.dumps(report))
""")
        faulty.chmod(0o700)
        with self.assertRaisesRegex(ValueError, "installed: .*input 255: expected 255, actual 254") as failure:
            check_reference.compare_cases(reference, faulty, [(name, [step])])
        self.assertNotIn("production:", str(failure.exception))

    def test_shared_runtime_fault(self):
        reference = self.reference()
        with patch.object(sys, "path", [str(ROOT / "scripts"), *sys.path]):
            import check_reference

        name = "runtime FILE --backend c"
        build = dict(check_reference.cases())[name][-1]
        faulty = replace(build, files={"inc.gilt": "program { let x = arg(1); assert(x < 255); print(x); }\n"})
        for case in (faulty, build, faulty):
            with self.subTest(files=case.files):
                if case is build:
                    self.assertEqual(check_reference.compare_cases(reference, self.tool, [(name, [case])]), (1, ()))
                    continue
                with self.assertRaises(ValueError) as failure:
                    check_reference.compare_cases(reference, self.tool, [(name, [case])])
                for role in ("production", "installed"):
                    self.assertIn(f"{role}: runtime inc.gilt --backend c --out app: input 254: "
                                  "expected '255\\n', actual '254\\n'", str(failure.exception))

    def test_installed_comparison_retains_boundary_failure(self):
        reference = self.reference()
        driver = self.tool
        with reference.open("rb") as binary:
            digest = hashlib.file_digest(binary, "sha256").hexdigest()
        rejected = run("python3", ROOT / "scripts/compare_installed.py", reference,
                       driver, "--current-checkout", "--sha256", "0" * 64, "--out", self.out, cwd=self.work)
        self.assertEqual(rejected.returncode, 2)
        self.assertIn("SHA-256 mismatch", rejected.stderr)
        self.assertFalse(self.out.exists())
        result = run("python3", ROOT / "scripts/compare_installed.py", reference,
                     driver, "--current-checkout", "--sha256", digest, "--out", self.out, cwd=self.work)
        self.assertEqual(result.returncode, 0, result.stderr)
        report = json.loads(self.out.read_text())
        self.assertEqual(report["production_sha256"], digest)
        self.assertIsNone(report["production_revision"])
        self.assertEqual(report["reference_kind"], "current_checkout")
        self.assertIn("if x == 255 { 0 }", report["input"])
        cases = report["cases"]
        self.assertEqual(cases["check boundary.gilt --edition 1 --json"]["status"], "passing")
        failed = cases["check boundary.gilt --json"]
        self.assertEqual(failed["status"], "passing")
        production = failed["production"]
        self.assertEqual(production["argv"], [str(reference), "check", "boundary.gilt", "--json"])
        self.assertEqual(production["exit"], 1)
        self.assertEqual(production["stderr"], "")
        evidence = json.loads(production["stdout"])
        self.assertEqual(evidence["diagnostics"][0]["counterexample"], {"x": 255})
        self.assertEqual(failed["installed"]["exit"], 1)
        self.assertEqual(failed["installed"]["stderr"], "")
        self.assertEqual(json.loads(failed["installed"]["stdout"]), evidence)
        tested = cases["test boundary.gilt --json"]
        self.assertEqual(tested["status"], "passing")
        for tool in ("production", "installed"):
            self.assertEqual(tested[tool]["exit"], 1)
            self.assertEqual(tested[tool]["stderr"], "")
            self.assertEqual(json.loads(tested[tool]["stdout"]), dict(evidence, tests_passed=1))
        inventory = report["inventory"]
        self.assertEqual(inventory["production"]["test FILE --json"], "passing")
        self.assertEqual(inventory["production"]["check FILE --json"], "passing")
        self.assertEqual(inventory["production"]["check FILE --edition 1 --json"], "passing")
        self.assertEqual(inventory["production"]["check FILE"], "untested")
        self.assertEqual(inventory["targets"]["native sharedlib direct"], "untested")
        self.assertEqual(inventory["rejections"]["web exe"], "untested")
        self.assertEqual(inventory["standalone"]["rebuild OUTPUT"], "untested")
        self.assertEqual(inventory["standalone"]["-h"], "untested")

    def test_transfer_policy_on_both_compilers(self):
        reference = self.reference()
        record = ROOT / "examples/transfer_result.gilt"
        run(reference, "--cli-version", "2", "test", record, check=True)
        examples = run(self.tool, "samples", record, check=True)
        self.assertEqual(examples.stdout, "examples passed: 6\n")
        scalar = ROOT / "examples/eligibility.gilt"
        baseline = self.work / "policy.json"
        run(reference, "baseline", scalar, "--out", baseline, check=True)
        cases = [
            ("100 20 30 1", (1, 70, 50)),
            ("100 20 30 0", (0, 100, 20)),
            ("100 20 0 1", (0, 100, 20)),
            ("9 20 10 1", (0, 9, 20)),
            (f"10 {MAX} 1 1", (0, 10, MAX)),
            (f"{MAX} 0 {MAX} 1", (1, 0, MAX)),
            (f"{MAX} {MAX-1} 1 1", (1, MAX-1, MAX)),
        ]
        inputs = "".join(f"{index} {args}\n" for args, _ in cases for index in (2, 3, 4))
        expected = "".join(f"{answer}\n" for _, answers in cases for answer in answers)
        for name, tool in [("standalone", self.tool), ("production", reference)]:
            out = self.work / name
            targets = NATIVE_WEB if tool == self.tool and MISSING else (*NATIVE_WEB, "--target", "wasm")
            run(tool, "build", scalar, "--baseline", baseline, *targets, "--out", out, check=True)
            if "wasm" in targets:
                self.assertTrue((out / "program.wasm").is_file())
            self.check_transfer_exports(out, inputs, expected, [None, None, "eligible", "debit", "credit"])

    @unittest.skipUnless(platform.system() == "Linux" and platform.machine() == "x86_64",
                         "requires Linux x86-64")
    @unittest.skipUnless(Path("/usr/bin/time").is_file(), "requires GNU time")
    def test_proof_cache_costs(self):
        result = run(sys.executable, ROOT / "scripts/check_proof_cache.py", self.tool, check=True)
        report = json.loads(result.stdout)
        self.assertIsNone(report["cold_build"]["cache_hits"])
        self.assertGreaterEqual(len(report["rechecks"]), 2)
        for sample in [report["cold_build"], *report["rechecks"]]:
            self.assertGreater(sample["elapsed_ns"], 0)
            self.assertGreater(sample["peak_rss_kib"], 0)
        for edit in report["rechecks"]:
            self.assertEqual((edit["cache_hits"], edit["solver_checks"]), (3, 4))
            self.assertEqual(edit["clean"]["cache_hits"], 0)
        for case in ("reviewed", "tool", "options"):
            self.assertEqual(report["command_hits"][case], [0, 4])
        self.assertEqual(report["command_hits"]["repeat"], [0, 4])
        self.assertEqual(report["failures"], {
            "source": {"x": "255"}, "dependency": {"x": "254"},
            "project": {"x": "253"}, "reviewed": None, "tool": None, "options": None,
            "example": None, "modular": None,
        })

    def test_modular_contracts(self):
        weak = ("fn left() -> u8 ensures result <= 1; { 0 } "
                "fn right() -> u8 ensures result <= 1; { 0 } "
                "fn invariant() -> bool ensures result; { left() + right() <= 1 }")
        for tool in (self.tool, self.reference()):
            self.source.write_text(weak)
            run(tool, "prove", self.source, check=True)
            args = (tool, "prove", self.source, "--modular")
            with self.subTest(tool=tool, output="json"):
                failed = run(*args, "--json")
                self.assertEqual(failed.returncode, 1, failed)
                failure = json.loads(failed.stdout)
                self.assertEqual(failure["status"], "failed")
                self.assertNotIn("counterexample", failure["diagnostics"][0])
                self.assertEqual(failure["diagnostics"][0]["code"], "contract-insufficient")
            with self.subTest(tool=tool, output="human"):
                human = run(*args)
                self.assertEqual(human.returncode, 1, human)
                message = human.stderr if tool == self.tool else human.stdout
                self.assertIn("contract-insufficient", message)
                self.assertIn("invariant", message)
                self.assertNotIn("counterexample:", message)
            self.source.write_text(weak.replace("result <= 1", "result == 0"))
            run(*args, check=True)
            self.assertEqual(json.loads(run(*args, "--json", check=True).stdout)["status"], "passed")

    def test_modular_reviewed_caller_edits(self):
        self.trusted.write_text("fn caller(x:u8)->u8 ensures result==x; { x } "
                                "fn exact(x:u8)->u8 ensures result==x; { x } "
                                "fn weak(x:u8)->u8 ensures true; { x }")
        program = ("fn caller(x:u8)->u8 ensures result==x; { exact(x) } "
                   "fn exact(x:u8)->u8 ensures result==x; { x } "
                   "fn weak(x:u8)->u8 ensures true; { x }")
        self.source.write_text(program)
        edit = self.work / "edited.gilt"
        flags = ("--modular", "--baseline", self.trusted, "--json")
        for candidate, reason in [
            (program.replace("ensures result==x; { x }", "ensures true; { x }"), "contract or test changed"),
            (program.replace("exact(x)", "weak(x)"), "contract-insufficient"),
            (program.replace("exact(x)", "exact(x) + 0"), None),
        ]:
            with self.subTest(reason=reason):
                edit.write_text(candidate)
                clean = run(self.tool, "prove", edit, *flags)
                cached = run(self.tool, "prove", self.source, *flags, "--recheck", edit)
                self.assertEqual(cached.returncode, clean.returncode)
                report = json.loads(cached.stdout)
                if reason:
                    self.assertEqual(clean.returncode, 1)
                    self.assertEqual(cached.stdout, clean.stdout)
                    problem, = report["diagnostics"]
                    self.assertIn(reason, problem["message"])
                    self.assertNotIn("counterexample", problem)
                    if reason == "contract-insufficient":
                        self.assertEqual(problem["function"], "caller")
                        self.assertEqual(problem["code"], reason)
                else:
                    self.assertEqual(clean.returncode, 0)
                    self.assertGreater(report["cache_hits"], 0)
                    self.assertEqual(dict(report, cache_hits=0), json.loads(clean.stdout))
                    self.assertEqual(report["diagnostics"], [])

    def test_modular_replay(self):
        program = ("fn caller(x:u64)->u64 ensures result == x; { x } "
                   f"fn pick(x:u64)->u64 ensures true; {{ if x == {MAX} {{ 0 }} else {{ x }} }}")
        self.trusted.write_text(program)
        self.source.write_text(program)
        edit = self.work / "edited.gilt"
        edit.write_text(program.replace("{ x }", "{ pick(x) }", 1))
        flags = ("--modular", "--baseline", self.trusted)
        clean = run(self.tool, "prove", edit, *flags, "--json")
        cached = run(self.tool, "prove", self.source, *flags, "--recheck", edit, "--json")
        self.assertEqual((clean.returncode, cached.returncode), (1, 1))
        self.assertEqual(clean.stdout, cached.stdout)
        problem = json.loads(clean.stdout)["diagnostics"][0]
        self.assertEqual(problem["source"], str(edit))
        self.assertEqual(problem["function"], "caller")
        self.assertEqual(problem["counterexample"], {"x": str(MAX)})
        self.assertEqual(problem["expression"], "result == x")
        human = run(self.tool, "prove", edit, *flags)
        self.assertEqual(human.returncode, 1)
        self.assertIn(f"x={MAX}", human.stderr)
        self.assertIn(f"{edit}: ", human.stderr)
        self.assertIn("caller", human.stderr)
        reference = run(self.reference(), "prove", edit, "--modular", "--json")
        self.assertEqual(reference.returncode, 1)
        self.assertEqual(json.loads(reference.stdout)["diagnostics"][0]["counterexample"], {"x": MAX})

    def test_driver_modular_recheck(self):
        source = ("fn caller(x:u8)->u8 ensures result==x; {pick(x)} "
                  "fn pick(x:u8)->u8 ensures result==x; {x}")
        self.source.write_text(source)
        edit = self.work / "edit.gilt"
        driver = self.tool
        flags = ("--modular", "--json")
        args = (driver, "prove", self.source, *flags, "--recheck", edit)
        edit.write_text(source)
        passed = json.loads(run(*args, check=True).stdout)
        self.assertEqual(passed["proof_mode"], "modular")
        self.assertEqual(passed["cache_hits"], 4)
        snapshot = self.work / "trusted.json"
        run(driver, "baseline", self.source, "--out", snapshot, check=True)
        self.trusted.write_text(source)
        for baseline in (snapshot, self.trusted):
            self.assertEqual(json.loads(run(*args, "--baseline", baseline, check=True).stdout), passed)
            edit.write_text(source.replace("ensures result==x;", "ensures true;"))
            rejected = run(*args, "--baseline", baseline)
            self.assertEqual(rejected.returncode, 1, rejected)
            self.assertIn("contract", json.loads(rejected.stdout)["diagnostics"][0]["message"])
            edit.write_text(source)
        for replacement, code in (("ensures true; {x}", "contract-insufficient"),
                                  ("ensures result==x; {0}", "counterexample")):
            edit.write_text(source.replace("ensures result==x; {x}", replacement))
            failed = run(*args)
            self.assertEqual(failed.returncode, 1, failed)
            clean = run(driver, "prove", edit, *flags)
            self.assertEqual(clean.returncode, 1, clean)
            self.assertEqual(failed.stdout, clean.stdout)
            diagnostics = json.loads(failed.stdout)["diagnostics"]
            if code == "counterexample":
                problem, blocked = diagnostics
                self.assertEqual(blocked["code"], "dependency-unverified")
                self.assertEqual(blocked["expression"], "pick(x)")
                self.assertEqual(blocked["function"], "caller")
            else:
                problem, = diagnostics
            self.assertEqual(problem["code"], code)
            self.assertEqual(problem["source"], str(edit))

    def test_modular_false_example(self):
        self.source.write_text("fn one()->u8 {1} test passes { true } test wrong { 1 == 2 }")
        failed = run(self.tool, "prove", self.source, "--modular", "--json")
        self.assertEqual(failed.returncode, 1)
        problem, = json.loads(failed.stdout)["diagnostics"]
        self.assertEqual(problem["expression"], "1 == 2")
        self.assertIn("wrong", problem["message"])

    def test_modular_replay_expressions(self):
        for program, expression, inputs in [
            ("fn bad()->bool ensures result; { false }", "result", {}),
            ("fn bad(x:u8)->u8 requires 1/x==1; { x }", "1/x==1", {"x": "0"}),
            ("fn bad(x:u8,y:bool)->u8 requires y; { x+1 }", "x+1", {"x": "255", "y": "1"}),
            ("fn bad(x:Option<u64>)->u64 { match x { Some(n)=>n+1, None=>0 } }",
             "match x { Some(n)=>n+1, None=>0 }", {"x": f"1 {MAX}"}),
            ("fn bad(x:Option<u8>)->u8 { match x { Some(n)=>n+1, None=>0 } }",
             "match x { Some(n)=>n+1, None=>0 }", {"x": "1 255"}),
            ("fn bad(n:u8)->u8 requires n<=1; ensures result==n; decreases n; "
             "{ if n==0 { 0 } else { bad(n-1) } }", "result==n", {"n": "1"}),
        ]:
            with self.subTest(program=program):
                self.source.write_text(program)
                failed = run(self.tool, "prove", self.source, "--modular", "--json")
                self.assertEqual(failed.returncode, 1)
                problem = json.loads(failed.stdout)["diagnostics"][0]
                self.assertEqual(problem["code"], "counterexample", problem)
                self.assertEqual(problem["counterexample"], inputs)
                self.assertEqual(problem["expression"], expression)
                self.assertEqual(program[problem["start"]:problem["end"]], expression)

    def test_modular_incomplete_replay(self):
        self.source.write_text("fn broken(x:u8,y:u8)->u8 requires y==1; { x+y }")
        solver = self.work / "solver"
        solver.write_text(
            '#!/bin/sh\ncat > "$QUERY"\necho query >> "$LOG"\n'
            'if [ "$(wc -l < "$LOG")" = "$STEP" ]; then\n'
            '  printf "%s" "$REPLY"; printf "%s" "$ERROR" >&2; exit "$STATUS"\nfi\n'
            'exec "$REAL" "$@" < "$QUERY"\n')
        solver.chmod(0o700)
        log = self.work / "log"
        valid = "sat\n((x0 255))\n((x1 1))\n"
        for step, reply, status, error in [
            (2, "sat\n", 1, ""), (3, "unknown\n", 0, ""), (3, "unsat\n", 124, ""),
            (3, "sat\n", 0, "warning"), (3, "unsat", 0, ""), (3, "sat\nsat\n", 0, ""),
            (4, "", 0, ""), (4, "unknown\n", 0, ""), (4, "bad\nunknown\n", 0, ""),
            (4, valid, 124, ""), (4, valid, 0, "error"),
            (4, valid[:-1], 0, ""), (4, valid + "extra\n", 0, ""),
            (4, valid.replace("x1", "x0"), 0, ""), (4, "sat\n((x0 255))\n", 0, ""),
            (4, valid.replace("255", "0"), 0, ""), (4, valid.replace("x1 1", "x1 0"), 0, ""),
            (4, valid.replace("255", "256"), 0, ""),
            (4, valid.replace("255", str(2**64 + 255)), 0, ""),
        ]:
            with self.subTest(step=step, reply=reply, status=status, error=error):
                log.write_text("")
                env = dict(os.environ, GILT_Z3=str(solver), QUERY=str(self.work / "query"),
                           REAL=os.getenv("GILT_Z3", "z3"), REPLY=reply, STATUS=str(status),
                           LOG=str(log), STEP=str(step), ERROR=error)
                result = run(self.tool, "prove", self.source, "--modular", "--json", env=env)
                self.assertEqual(result.returncode, 2)
                problem = json.loads(result.stdout)["diagnostics"][0]
                self.assertEqual(problem["code"], "incomplete")
                if status == 124:
                    self.assertIn("solver timeout", problem["message"])
                elif status or error:
                    self.assertIn("solver failed", problem["message"])
                elif reply == "unknown\n":
                    self.assertIn("solver returned unknown", problem["message"])
                elif reply == "bad\nunknown\n":
                    self.assertIn("unexpected solver response", problem["message"])
                self.assertNotIn("counterexample", problem)
                self.assertEqual(len(log.read_text().splitlines()), step)

    def test_modular_reviewed_programs(self):
        for name in ("transfer", "recovery"):
            source = ROOT / f"examples/{name}.gilt"
            baseline = source.with_suffix(".contracts.json")
            for tool in (self.tool, self.reference()):
                run(tool, "prove", source, "--baseline", baseline, "--modular", check=True)
        self.trusted.write_text("fn id(x:u8)->u8 ensures result==x; {x}")
        self.source.write_bytes(self.trusted.read_bytes())
        edit = self.work / "edited.gilt"
        for change in (self.trusted.read_text().replace("result==x", "true"),
                       self.trusted.read_text() + " test broken {id(3)==4}"):
            edit.write_text(change)
            failed = run(self.tool, "prove", self.source, "--modular", "--recheck", edit,
                         "--baseline", self.trusted)
            self.assertNotEqual(failed.returncode, 0)
        edit.write_text(self.trusted.read_text() + " test broken {id(3)==4}")
        failed = run(self.tool, "prove", edit, "--modular")
        self.assertNotEqual(failed.returncode, 0)
        self.assertIn("broken", failed.stderr)

    def test_match_scrutinee_and_identifier(self):
        for expression in ["(x)", "if b { x } else { None }", "if b { x } else { x }"]:
            arm = "match(n)" if expression == "(x)" else "n"
            self.source.write_text(
                "fn match(n:u8)->u8 { n } fn read(x:Option<u8>,b:bool)->u8 { "
                f"match {expression} {{ Some(n)=>{arm}, None=>0 }} }} "
                "test value { read(Some(7),true)==7 }")
            run(self.tool, "samples", self.source, check=True)

    def test_call_path_limit(self):
        for reverse in (False, True):
            for edges in (64, 65):
                functions = ["fn f0()->u8 { 1 }"] + [
                    f"fn f{i}()->u8 {{ f{i-1}() }}" for i in range(1, edges + 1)]
                if reverse:
                    functions.reverse()
                self.source.write_text("\n".join(functions))
                result = run(self.tool, "check", self.source, "--edition", "1")
                self.assertEqual(result.returncode, int(edges > 64), result)
                if edges > 64:
                    self.assertIn("64", result.stdout)

    def test_modular_recursive_admission(self):
        base = ("fn down(n:u8)->u8 ensures result==0; decreases n; "
                "{if n==0 {0} else {down(n-1)}} "
                "fn via()->u8 ensures result==0; {down(0)} ")
        for call in ["down(0)", "via()"]:
            with self.subTest(call=call):
                self.source.write_text(base + f"fn use()->u8 requires {call}==0; {{0}}")
                failed = run(self.tool, "prove", self.source, "--modular", "--json")
                self.assertNotEqual(failed.returncode, 0)
                problem, = json.loads(failed.stdout)["diagnostics"]
                self.assertEqual(problem["code"], "incomplete")
                self.assertEqual(problem["expression"], call + "==0")
                self.assertNotIn("counterexample", problem)

    def test_modular_calls(self):
        guarded = ("fn caller(x:u8)->u8 ensures result == x; "
                   "{ if x == 0 { 0 } else { pick(x) } } "
                   "fn pick(x:u8)->u8 requires x != 0; requires 255 / x > 0; "
                   "ensures result == x; { x }")
        for program, passes in [
            (guarded, True),
            (guarded.replace("x == 0", "false"), False),
            (guarded.replace("requires x != 0; ", ""), False),
            (guarded.replace("result == x;", "result == 0;", 1), False),
            ("fn pick(x:u64)->u64 ensures true; {x} "
             "fn same(x:u64)->bool ensures result; {pick(x)==pick(x)}", True),
            ("fn pick()->u8 ensures true; {0} fn caller()->u8 {pick() + 1}", False),
            ("fn pick()->u8 ensures true; {0} fn caller()->bool ensures result; {pick() <= 255}", True),
            ("fn id(x:u8)->u8 {x} fn bad()->bool ensures id(256) == 0; {true}", False),
            ("fn down(n:u8)->u8 ensures result==0; decreases n; {if n==0 {0} else {down(n-1)}} "
             "fn use()->u8 ensures result==0; {down(2)}", True),
        ]:
            self.source.write_text(program)
            for tool in (self.tool, self.reference()):
                with self.subTest(tool=tool, program=program):
                    result = run(tool, "prove", self.source, "--modular")
                    self.assertEqual(result.returncode == 0, passes, result)

    def test_modular_cache_requires_concrete_admission(self):
        program = ("fn caller()->u8 ensures result == 0; { if pick() == 0 { helper() } else { 0 } } "
                   "fn helper()->u8 requires pick() == 0; ensures result == 0; { 0 } "
                   "fn pick()->u8 ensures result <= 1; { 0 }")
        self.trusted.write_text(program)
        self.source.write_text(program)
        edit = self.work / "edit.gilt"
        log = self.work / "queries"
        solver = self.work / "solver"
        solver.write_text('#!/bin/sh\necho query >> "$LOG"\nexec "$REAL" "$@"\n')
        solver.chmod(0o700)
        env = dict(os.environ, GILT_Z3=str(solver), LOG=str(log), REAL=os.getenv("GILT_Z3", "z3"))
        args = (self.tool, "prove", self.source, "--modular", "--baseline", self.trusted,
                "--json", "--recheck", edit)
        edit.write_text(program.replace("<= 1; { 0 }", "<= 1; { 0 + 0 }"))
        result = run(*args, env=env, check=True)
        self.assertEqual(json.loads(result.stdout)["cache_hits"], 4)
        self.assertEqual(len(log.read_text().splitlines()), 8)
        log.unlink()
        edit.write_text(program.replace("<= 1; { 0 }", "<= 1; { 1 }"))
        rejected = run(*args, env=env)
        self.assertNotEqual(rejected.returncode, 0)
        self.assertEqual(len(log.read_text().splitlines()), 8)
        problem = json.loads(rejected.stdout)["diagnostics"][0]
        self.assertEqual(problem["function"], "helper")
        self.assertIn("callers blocked", problem["message"])
        clean = run(self.tool, "prove", edit, "--modular", "--baseline", self.trusted, "--json")
        self.assertEqual(clean.stdout, rejected.stdout)
        self.assertNotEqual(run(self.reference(), "prove", edit, "--modular").returncode, 0)

    def test_modular_incomplete_callee(self):
        self.trusted.write_text("fn caller(x:u8)->u8 ensures result==x; { x } "
                                "fn leaf(x:u8)->u8 ensures result==x; { x }")
        program = ("fn caller(x:u8)->u8 ensures result==x; { leaf(x) } "
                   "fn leaf(x:u8)->u8 ensures result==x; { x }")
        self.source.write_text(program)
        edit = self.work / "edit.gilt"
        edit.write_text(program.replace("{ x }", "{ x + 0 }"))
        solver = self.work / "solver"
        solver.write_text(
            '#!/bin/sh\ncat > "$QUERY"\n'
            'if grep -q "(b43 " "$QUERY"; then printf "%b" "$REPLY"; exit "$STATUS"; fi\n'
            'exec "$REAL" "$@" < "$QUERY"\n')
        solver.chmod(0o700)
        flags = ("--modular", "--baseline", self.trusted, "--json")
        missing = run(self.tool, "prove", edit, *flags, env=dict(os.environ, GILT_Z3="/missing"))
        self.assertEqual(missing.returncode, 2)
        problem, blocked = json.loads(missing.stdout)["diagnostics"]
        self.assertEqual(blocked["code"], "dependency-unverified")
        self.assertIn("missing Z3 executable", problem["message"])
        self.assertNotIn("counterexample", problem)
        for reply, status, reason in [
            ("", 0, "unexpected solver response"), ("unknown\n", 0, "solver returned unknown"),
            ("unsat", 0, "unexpected solver response"), ("unsat\nsat\n", 0, "unexpected solver response"),
            ("wrong\nunknown\n", 0, "unexpected solver response"),
            ("unsat\n", 124, "solver timeout"), ("unsat\n", 1, "solver failed"),
        ]:
            with self.subTest(reply=reply, status=status):
                env = dict(os.environ, GILT_Z3=str(solver), QUERY=str(self.work / "query"),
                           REAL=os.getenv("GILT_Z3", "z3"), REPLY=reply, STATUS=str(status))
                failed = run(self.tool, "prove", self.source, *flags, "--recheck", edit, env=env)
                clean = run(self.tool, "prove", edit, *flags, env=env)
                self.assertEqual((clean.returncode, failed.returncode), (2, 2))
                self.assertEqual(clean.stdout, failed.stdout)
                problem = json.loads(failed.stdout)["diagnostics"][0]
                self.assertEqual(problem["code"], "incomplete")
                self.assertIn(reason, problem["message"])
                self.assertIn("callers blocked", problem["message"])
                self.assertEqual(problem["function"], "leaf")
                self.assertEqual(problem["source"], str(edit))
                self.assertNotIn("counterexample", problem)

    def test_cli_build_contract(self):
        reference = self.reference()
        self.trusted.write_text("fn id(x:u8)->u8 ensures result==x; {x}")
        baseline = self.work / "reviewed.json"
        run(reference, "baseline", self.trusted, "--out", baseline, check=True)
        runtime = self.work / "runtime.gilt"
        runtime.write_text("program { assert(0); }")
        build = ("build", self.source, "--baseline", baseline)
        native = ("--target", "native")
        for tool in (reference, self.tool):
            self.source.write_text("fn id(x:u8)->u8 ensures result==x; {x+0}")
            for args, diagnostic in [
                (("runtime", runtime, "--out", "--verify"), "expected a value for"),
                (("runtime", runtime, "--out", ""), "expected a value for"),
                (("runtime", runtime, "--backend", "--out", self.out), "--backend"),
                ((*build, "--out"), "--out"),
                ((*build, "--out", "--target"), "--out"),
                ((*build, "--target", "both", "--out", self.out),
                 "--target native --target web" if tool == reference else "--target native|web|wasm|all"),
                ((*build, *native, "--emit", "module", "--out", self.out),
                 "unsupported target" if tool == reference else "use --target web or --target wasm"),
            ]:
                with self.subTest(tool=tool, args=args):
                    before = set(self.work.iterdir())
                    result = run(tool, *args, cwd=self.work)
                    self.assertEqual(result.returncode, 2, result)
                    self.assertIn(diagnostic, result.stderr)
                    self.assertEqual(set(self.work.iterdir()), before)

            selections = [(), native, (*native, *native)]
            if platform.system() == "Linux" and platform.machine() == "x86_64":
                alias = ("--target", "linux-x86_64")
                if tool == reference:
                    selections.extend([alias, (*native, *alias)])
                else:
                    rejected = run(tool, *build, *alias, "--out", self.out)
                    self.assertEqual(rejected.returncode, 2)
                    self.assertIn("--target native|web|wasm|all", rejected.stderr)
                    self.assertFalse(self.out.exists())
            for flags in selections:
                with self.subTest(tool=tool, flags=flags):
                    run(tool, *build, *flags, "--out", self.out, check=True)
                    report = json.loads((self.out / "build.json").read_bytes())
                    self.assertEqual(report["source_proof"]["status"], "passed")
                    artifact, = report["artifacts"]
                    self.assertEqual(artifact["path"], "program")
                    program = self.out / "program"
                    self.assertEqual(run(program, input="0 255\n", check=True).stdout, "255\n")
                    shutil.rmtree(self.out)

            self.source.write_text("fn id(x:u8)->u8 ensures result==x; {0}")
            result = run(tool, *build, "--out", self.out)
            self.assertEqual(result.returncode, 1, result)
            self.assertIn("failed" if tool == reference else "counterexample: id", result.stdout + result.stderr)
            self.assertFalse(self.out.exists())

    def test_compiler_compatibility(self):
        reference = self.reference()
        for name in ("counter.gilt", "transfer.gilt", "recovery.gilt",
                     "tail.gilt", "unions.gilt", "native.gilt"):
            with self.subTest(name=name):
                source = ROOT / "examples" / name
                snapshots = []
                for tool in (reference, self.tool):
                    self.source.write_text(source.read_text().strip())
                    run(tool, "fmt", self.source, check=True)
                    run(tool, "fmt", self.source, "--check", check=True)
                    contracts = self.work / f"{name}-{len(snapshots)}.json"
                    run(tool, "baseline", self.source, "--out", contracts, check=True)
                    snapshots.append((self.source.read_bytes(), json.loads(contracts.read_text())))
                    reviewed = source.with_suffix(".contracts.json")
                    flags = ["--baseline", reviewed] if reviewed.exists() else []
                    run(tool, "prove", source, *flags, check=True)
                self.assertEqual(*snapshots)

        for text in ("fn f(x:u8)->bool { x }", "fn f(x:u8)->u8 { x @ 1 }",
                     "fn f(x:u8)->u8 {x} test wrong { f(1)==2 }"):
            self.source.write_text(text)
            for tool in (reference, self.tool):
                self.assertNotEqual(run(tool, "samples", self.source).returncode, 0)
        broken = ROOT / "examples/broken.gilt"
        rust = run(reference, "prove", broken, "--json")
        stage = run(self.tool, "prove", broken)
        self.assertNotEqual(rust.returncode, 0)
        self.assertNotEqual(stage.returncode, 0)
        self.assertEqual(json.loads(rust.stdout)["diagnostics"][0]["counterexample"], {"x": 255})
        self.assertIn("x0 255", stage.stderr)

    def test_forward_calls(self):
        self.trusted.write_text("""
            fn choose(x:u8,y:u8)->u8 ensures result==second(y,x); {second(y,x)}
            test later { choose(3,7)==3 && second(8,4)==4 }
            fn second(x:u8,y:u8)->u8 {identity(y)}
            fn identity(x:u8)->u8 {x}
        """)
        self.source.write_bytes(self.trusted.read_bytes())
        run(self.tool, "samples", self.source, check=True)
        builds = [TARGETS]
        if platform.system() == "Linux" and platform.machine() == "x86_64":
            builds.append(("--backend", "direct"))
        for targets in builds:
            self.build(targets, check=True)
            result = run(self.out / "program", input="0 3 7\n1 8 4\n2 91\n", check=True)
            self.assertEqual(result.stdout, "3\n4\n91\n")
            if targets == TARGETS:
                run("node", "--input-type=module", "-e", """
                    import {choose, second} from './program.mjs';
                    import {existsSync, readFileSync} from 'node:fs';
                    if (choose(3,7)!==3 || second(8,4)!==4) throw Error('web');
                    if (existsSync('program.wasm')) {
                        const {instance} = await WebAssembly.instantiate(readFileSync('program.wasm'));
                        if (instance.exports.choose(3,7)!==3) throw Error('wasm');
                    }
                """, cwd=self.out, check=True)
            shutil.rmtree(self.out)
        run(self.reference(), "prove", self.source, check=True)

    @unittest.skipUnless(platform.system() == "Linux" and platform.machine() == "x86_64",
                         "requires Linux x86-64")
    def test_reviewed_declaration_order(self):
        self.source.write_text("fn same(x:bool)->bool ensures result==x; ensures true; {!flip(x)} "
                               "fn flip(x:bool)->bool {!x}")
        helper_first = self.work / "helper-first.gilt"
        reviews = {
            self.trusted: (b"fn same(x:bool)->bool ensures result==x; ensures true; {!flip(x)}\n"
                           b"fn flip(x:bool)->bool {!x}"),
            helper_first: (b"fn flip(x:bool)->bool {!x}\n"
                           b"fn same(x:bool)->bool ensures result==x; ensures true; {!flip(x)}"),
        }
        for path, content in reviews.items():
            path.write_bytes(content)
        mismatch = (self.source, "--baseline", helper_first)
        failed = run(self.tool, "build", *mismatch, "--backend", "direct", "--out", self.out)
        self.assertEqual(failed.returncode, 1)
        self.assertFalse(self.out.exists())
        self.assertIn("baseline mismatch at declaration 1: expected fn flip, found fn same", failed.stderr)
        failed = run(self.tool, "prove", *mismatch, "--json")
        self.assertEqual(failed.returncode, 1)
        error, = json.loads(failed.stdout)["diagnostics"]
        self.assertIn("expected fn flip, found fn same", error["message"])
        self.assertEqual(error["expression"], "fn same(x:bool)->bool")
        run(self.tool, "prove", self.source, "--baseline", self.trusted, check=True)
        self.build(("--backend", "direct"), check=True)
        result = run(self.out / "program", input="0 1\n1 1\n", check=True)
        self.assertEqual(result.stdout, "1\n0\n")
        for path, content in reviews.items():
            self.assertEqual(path.read_bytes(), content)

    def test_json_review_preserves_clause_order(self):
        self.source.write_text("fn same(x:bool)->bool ensures result==x; ensures true; {!flip(x)} "
                               "fn flip(x:bool)->bool {!x}")
        snapshot = b"""{
            "schema_version": 1, "semantics": "proof-pure-unsigned-v2",
            "functions": {
                "flip": {"parameters": [["x","bool"]], "returns": "bool",
                         "requires": [], "ensures": []},
                "same": {"parameters": [["x","bool"]], "returns": "bool",
                         "requires": [], "ensures": ["(result == x)", "true"]}
            }
        }"""
        reviewed = self.work / "helper-first.json"
        reordered = self.work / "reordered-clauses.json"
        other = snapshot.replace(b'"(result == x)", "true"', b'"true", "(result == x)"')
        reviewed.write_bytes(snapshot)
        reordered.write_bytes(other)
        failed = run(self.tool, "build", self.source, "--baseline", reordered, "--out", self.out)
        self.assertEqual(failed.returncode, 1)
        self.assertIn("contract changed", failed.stderr)
        self.assertFalse(self.out.exists())
        for compiler in ("standalone", "production"):
            with self.subTest(compiler=compiler):
                tool = self.tool if compiler == "standalone" else self.reference()
                run(tool, "prove", self.source, "--baseline", reviewed, check=True)
                failed = run(tool, "prove", self.source, "--baseline", reordered)
                self.assertEqual(failed.returncode, 1)
                if compiler == "standalone":
                    self.assertIn("contract changed", failed.stderr)
                else:
                    self.assertIn("contract-changed", failed.stdout)
                self.assertEqual(reviewed.read_bytes(), snapshot)
                self.assertEqual(reordered.read_bytes(), other)

    def test_forward_call_diagnostics(self):
        for text, expression, reason in [
            ("fn f()->u8 {1} fn f()->u8 {2}", "f", "duplicate"),
            ("fn f()->u8 {g(3)} fn g()->u8 {0}", "g(3)", "argument count"),
            ("test t { g() } fn g(x:bool)->bool {x}", "g()", "argument count"),
            ("fn f()->u8 {g(true)} fn g(x:u8)->u8 {x}", "true", "expected `u8`, found `bool`"),
            ("fn f(x:i16,y:u32)->i16 {x+y}", "y", "expected `i16`, found `u32`"),
            ("fn f()->u8 requires missing(); {1}", "missing()", "unknown function"),
            ("fn f()->u8 {g()} fn g()->u8 {f()}", "f()", "cycle"),
            ("fn f()->bool ensures g(); {true} fn g()->bool {f()}", "f()", "cycle"),
            ("fn f(x:u8)->u8 decreases x; {f(x)}", "f(x)", "recursion"),
        ]:
            with self.subTest(text=text):
                self.source.write_text(text)
                result = run(self.tool, "prove", self.source, "--json")
                self.assertEqual(result.returncode, 2, result)
                error, = json.loads(result.stdout)["diagnostics"]
                self.assertIn(reason, error["message"])
                start = text.rindex(expression)
                self.assertEqual((error["start"], error["end"], error["expression"]),
                                 (start, start+len(expression), expression))

    def test_forward_contract_counterexample(self):
        reviewed = ("fn keep(x:u8)->u8 requires allowed(x); ensures result==x; {x} "
                    "test one { keep(1)==1 } fn allowed(n:u8)->bool {n==1}")
        self.trusted.write_text(reviewed)
        self.source.write_text(reviewed)
        args = ("prove", self.source, "--baseline", self.trusted, "--json")
        run(self.tool, *args, check=True)
        self.source.write_text(reviewed.replace("{x}", "{0}"))
        failed = run(self.tool, *args)
        self.assertEqual(failed.returncode, 1)
        error, example = json.loads(failed.stdout)["diagnostics"]
        self.assertEqual(error["function"], "keep")
        self.assertEqual(error["expression"], "result==x")
        self.assertEqual(error["counterexample"], {"x": "1"})
        self.assertEqual(example["message"], "failed test: one")
        self.assertEqual(example["expression"], "keep(1)==1")
        self.assertNotIn("counterexample", example)
        self.assertEqual(self.trusted.read_text(), reviewed)

    def test_known_frontend_differences(self):
        text = "/// Returns its argument.\nfn identity(x:u8)->u8 {x}"
        self.source.write_text(text)
        self.assertNotEqual(run(self.tool, "fmt", self.source).returncode, 0)
        self.assertEqual(self.source.read_text(), text)
        run(self.reference(), "fmt", self.source, check=True)

    def test_shared_transfer_baseline(self):
        source = ROOT / "examples/transfer.gilt"
        reviewed = source.with_suffix(".contracts.json")
        for index, tool in enumerate((self.reference(), self.tool)):
            command = [tool, "build", self.source, "--baseline", reviewed]
            out = self.work / str(index)
            self.source.write_text(source.read_text().replace("{ (sender - amount) } else { sender }\n}",
                                                              "{ sender } else { sender }\n}"))
            self.assertNotEqual(self.source.read_bytes(), source.read_bytes())
            self.assertNotEqual(run(*command, *NATIVE_WEB, "--out", out).returncode, 0)
            self.assertFalse(out.exists())
            self.source.write_bytes(source.read_bytes())
            targets = TARGETS if index else NATIVE_WEB
            run(*command, *targets, "--out", out, check=True)
            if not index:
                wasm = self.work / "wasm"
                run(*command, "--target", "wasm", "--out", wasm, check=True)
                shutil.copy(wasm / "program.wasm", out)
            if not index or "all" in targets:
                self.assertTrue((out / "program.wasm").is_file())
            self.check_transfer(out)

    def transfer_cases(self):
        requests = []
        expected = []
        values = [0, 1, 2**53+1, 2**63, MAX-1, MAX]
        for x, y, amount, auth in itertools.product(values, values, values, [0, 1]):
            permitted = auth and x >= amount and y + amount <= MAX
            delta = amount if permitted else 0
            for i, value in enumerate([int(permitted), x-delta, y+delta, 1]):
                requests.append(f"{i} {x} {y} {amount} {auth}\n")
                expected.append(f"{value}\n")
        return "".join(requests), "".join(expected)

    def check_transfer(self, out):
        inputs, answers = self.transfer_cases()
        self.check_transfer_exports(out, inputs, answers, ["can_transfer", "debit", "credit", "transfer_laws"])

    def check_transfer_exports(self, out, inputs, answers, names):
        self.assertEqual(run(out / "program", input=inputs, check=True).stdout, answers)
        js = """
        import {readFileSync,existsSync} from 'node:fs';
        import * as app from './program.mjs';
        const wasm = existsSync('program.wasm') &&
          (await WebAssembly.instantiate(readFileSync('program.wasm'))).instance.exports;
        const names = JSON.parse(process.argv[1]);
        for(const row of readFileSync(0,'utf8').trim().split('\\n')){
          const [i,x,y,n,auth] = row.split(' ').map(BigInt);
          const name = names[i];
          const value = BigInt(app[name](x,y,n,!!auth));
          if(wasm && value!==BigInt.asUintN(64,BigInt(wasm[name](x,y,n,Number(auth)))))
              throw Error(row);
          console.log(String(value));
        }
        """
        output = run("node", "--input-type=module", "-e", js, json.dumps(names),
                     cwd=out, input=inputs, check=True)
        self.assertEqual(output.stdout, answers)

    def test_tail_induction_and_simultaneous_updates(self):
        source = (ROOT / "examples/tail.gilt").read_text()
        self.trusted.write_text(source)
        for mutant in [
            source.replace("{ a } else { swap", "{ b } else { swap"),
            source.replace("n - 1", "n - 2"),
            source.replace("n - 1", "n"),
            source.replace(", b, a)", ", a, b)"),
            source.replace("decreases n", "decreases a"),
            source.replace("swap((n - 1)", "1 + swap((n - 1)"),
        ]:
            self.source.write_text(mutant)
            self.assertNotEqual(self.build().returncode, 0)
            self.assertFalse(self.out.exists())
        self.source.write_text(source)
        self.build(TARGETS, check=True)
        requests = "".join(f"0 {n} {MAX} 20\n" for n in (0, 1, 1000000, 1000001))
        values = f"{MAX}\n20\n{MAX}\n20\n"
        native = run("sh", "-c", "ulimit -s 256 && exec ./program", cwd=self.out,
                     input=requests, check=True)
        self.assertEqual(native.stdout, values)
        js = """
        import {swap} from './program.mjs';
        import {existsSync,readFileSync} from 'node:fs';
        const wasm = existsSync('program.wasm') &&
          (await WebAssembly.instantiate(readFileSync('program.wasm'))).instance.exports;
        const max = (1n<<64n)-1n;
        for(const n of [0n,1n,1000000n,1000001n]){
            const v = swap(n,max,20n);
            if(wasm && BigInt.asUintN(64,wasm.swap(n,max,20n))!==v) throw Error(String(n));
            console.log(String(v));
        }
        """
        output = run("node", "--stack-size=256", "--input-type=module", "-e", js,
                     cwd=self.out, check=True)
        self.assertEqual(output.stdout, values)

    def test_step_preserves_precondition(self):
        text = """fn add(n:u64,a:u64)->u64
            requires n+a<=18446744073709551615;
            ensures result==n+a;
            decreases n;
            { if n>0 { add(n-1,a+1) } else { a } }"""
        self.source.write_text(text.replace("requires n+", "requires n!=1; requires n+"))
        self.assertNotEqual(run(self.tool, "prove", self.source).returncode, 0)
        self.source.write_text(text)
        self.trusted.write_text(text)
        self.build(check=True)
        self.assertEqual(run(self.out / "program", input="0 1000000 5\n", check=True).stdout,
                         "1000005\n")

    def test_union_results_and_invalid_inputs(self):
        source = (ROOT / "examples/unions.gilt").read_text() + """
        fn keep(v: Result<u64,bool>)->Result<u64,bool>
          ensures match result {
            Ok(x) => match v { Ok(a)=> a==x, Err(b)=>false },
            Err(y)=> match v { Ok(a)=>false, Err(b)=>b==y }
          };
        { match v { Err(f)=>Err(f), Ok(n)=>Ok(n) } }
        fn get(v: Option<u64>)->u64
          ensures result==match v { None=>0, Some(c)=>c };
        { match v { Some(a)=>a, None=>0 } }
        test get_some { get(Some(123))==123 }
        """
        self.trusted.write_text(source)
        for mutant in [
            source.replace("Some((x + 1))", "Some(x)"),
            source.replace("Err(1)", "Ok(1)"),
            source.replace("Ok(n)=>Ok(n)", "Ok(n)=>Ok(0)"),
            source.replace("None=>0 } }", "Some(b)=>0 } }"),
            source.replace("Some(a)=>a, None=>0", "Some(a)=>a"),
            source.replace("Err(f)=>Err(f)", "Err(f)=>Ok(f)"),
        ]:
            with self.subTest(mutant=mutant):
                self.source.write_text(mutant)
                self.assertNotEqual(self.build().returncode, 0)
                self.assertFalse(self.out.exists())
        self.source.write_text(source)
        self.build(TARGETS, check=True)
        requests = [f"0 {x}\n" for x in range(256)]
        answers = [f"1 {x+1}\n" for x in range(255)] + ["0 0\n"]
        for x, d in itertools.product(range(256), repeat=2):
            requests.append(f"1 {x} {d}\n")
            answers.append(f"0 {x//d}\n" if d else "1 1\n")
        requests.extend([f"2 0 {MAX}\n", "2 1 1\n", f"3 1 {MAX}\n"])
        answers.extend([f"0 {MAX}\n", "1 1\n", f"{MAX}\n"])
        inputs = "".join(requests)
        native = run(self.out / "program", input=inputs, check=True)
        self.assertEqual(native.stdout, "".join(answers))
        for invalid in ("2 2 0", "2 1 2", "3 0 1"):
            self.assertEqual(run(self.out / "program", input=invalid).returncode, 4)
        js = """
        import {readFileSync,existsSync} from 'node:fs';
        import {strict as assert} from 'node:assert';
        import * as app from './program.mjs';
        const wasm = existsSync('program.wasm') &&
          (await WebAssembly.instantiate(readFileSync('program.wasm'))).instance.exports;
        const names = ['successor','quotient','keep','get'];
        const rows=[];
        for(const row of readFileSync(0,'utf8').trim().split('\\n')){
          const [i,x,y]=row.split(' ').map(BigInt);
          const name=names[i];
          const pair = i>=2n;
          const args=pair ? [[Number(x),i===2n && x===1n ? !!y : y]]
                          : i===0n ? [Number(x)] : [Number(x),Number(y)];
          const value=app[name](...args);
          const fields=v=>[].concat(v).map(z=>BigInt.asUintN(64,BigInt(z))).join(' ');
          if(wasm){
            const result=wasm[name](Number(x),pair?y:Number(y));
            assert.equal(fields(result),fields(value));
          }
          rows.push(fields(value));
        }
        for(const [name,tag,payload] of [['keep',2,0n],['keep',1,2n],['get',0,1n]]){
          assert.throws(()=>app[name]([tag,payload]),RangeError);
          if(wasm)assert.throws(()=>wasm[name](tag,payload),WebAssembly.RuntimeError);
        }
        console.log(rows.join('\\n'));
        """
        output = run("node", "--input-type=module", "-e", js, cwd=self.out, input=inputs, check=True)
        self.assertEqual(output.stdout, "".join(answers))
