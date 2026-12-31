import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import stat
import subprocess
import tarfile


BOOTSTRAP_SOURCES = {name: f"bootstrap/{name}" for name in """
gilt compiler.gilt scan.gilt rules.gilt tables.gilt pure.gilt named.gilt project.gilt
operator.gilt precedence.gilt punctuation.gilt lexer.gilt identifier.gilt
compiler.in scan.in byte_classes.in operator_pairs.in precedence.in
baseline.gilt samples.gilt elf.gilt integer.gilt lower.gilt response.gilt report.gilt
driver.c driver.gilt projects.gilt imperative.gilt preview.gilt editor.gilt rebuild.gilt modular.gilt
application-native.mjs application-runtime.mjs application-starters.json application-web.mjs application.mjs
docs.mjs package.mjs release.mjs scalar.h scalar.mjs scalar.smt2
""".split()}
BOOTSTRAP_SOURCES.update({
    "runtime.c": "src/runtime.c",
    "native_io.c": "src/native_io.c",
    "native_strings.h": "src/native_strings.h",
    "native_strings.c": "src/native_strings.c",
    "http.c": "src/runtime/http.c",
    "json.js": "src/web/json.js",
})
BOOTSTRAP_FILES = list(BOOTSTRAP_SOURCES)
GPL3_SHA256 = "3972dc9744f6499f0f9b2dbf76696f2ae7ad8af9b23dde66d6af86c9dfb36986"
PACKAGE_SOURCES = {"LICENSE": "LICENSE", "unions.gilt": "examples/unions.gilt"}
PACKAGE_SOURCES.update({f"bootstrap/{name}": source for name, source in BOOTSTRAP_SOURCES.items()})
PACKAGE_FILES = {"gilt", "licenses.txt", "COPYRIGHT-library.html"} | PACKAGE_SOURCES.keys()
ABSOLUTE_PATH = re.compile(
    rb"(?<![\w./-])(?:-[A-Za-z][\w-]*)?(?P<path>/[\w.+~-]+(?: [\w.+~-]+)*/[\w.+~-])"
)
RUST_SOURCE = re.compile(
    rb"/(?:rustc/[0-9a-f]{40}/library/(?:core|alloc|std(?:/src/\.\./\.\./backtrace)?)|"
    rb"cargo/registry/(?:src/index\.crates\.io-)?[0-9a-f]{16}/[\w-]+-\d+\.\d+\.\d+)"
    rb"/src/(?:[\w-]+/)*[\w-]+\.rs(?![\w./-])"
)
RUNTIME_PATH = re.compile(
    rb"/(?:bin/sh|dev/(?:null|urandom|random(?:poll)?)|proc/self/exe|"
    rb"sys/fs/cgroup/cpu/sys/fs/cgroup/cpu,cpuacct|lib64/ld-linux-x86-64\.so\.2|"
    rb"checkout/src/llvm-project/llvm [0-9a-f]{40})(?![\w./-])"
)
X86_MOVABS_PATH = re.compile(
    rb"(?<=[\x48-\x4f][\xb8-\xbf])/(?:dev/ran|dev/ura|proc/se|sys/fs/|usr/lib)"
    rb"(?=[\x40-\x4f]?[^\x20-\x7e])"
)
PACKED_RUNTIME_STRINGS = (
    b"/usr/lib/libSystem.B.dylibfatal runtime error: thread local panicked on drop, aborting\n",
    b"/dev/randomfailed to generate random datathe number of hardware threads is not known "
    b"for the target platform/usr/lib/debug/.build-id//usr/lib/debugfatal runtime error: "
    b"the System allocator may not use TLS with destructors, aborting\n",
)
LINKER_ARGUMENTS = re.compile(
    rb"(?:/usr/lib/libSystem\.B\.dylib|"
    rb"(?:/(?:nodefaultlib|machine:x64|timestamp:0|implib:program\.lib|out:program\.dll|dll|noentry))+)"
    rb"(?:(?![\w./-])|(?=(?:program)+\.(?:mjs|obj|lib|dll)(?![./-])))"
)


def output(*args):
    return subprocess.check_output(args, text=True, env=dict(os.environ, LC_ALL="C")).strip()


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def runtime(binary, host):
    elf = output("readelf", "-h", "-d", "-V", "-W", binary)
    if host.startswith("x86_64-") and not re.search(r"Machine:\s+Advanced Micro Devices X86-64", elf):
        raise SystemExit(f"gilt: expected an x86-64 executable for {host}")
    versions = re.findall(r"Name: GLIBC_([\d.]+)\s+Flags: none", elf)
    if not versions:
        raise SystemExit("gilt: missing required glibc symbol versions")
    return {
        "libraries": sorted(re.findall(r"NEEDED.*?\[(.*?)\]", elf)),
        "glibc_min": max(versions, key=lambda v: tuple(map(int, v.split(".")))),
    }


def cargo_features(host):
    features = output("cargo", "tree", "--locked", "--target", host, "--depth", "0",
                      "--edges", "normal,build", "--prefix", "none", "--format", "{f}")
    return sorted(features.split(",")) if features else []


def manifest_fields(archive, root):
    from compiler_version import reference_version

    version = reference_version(Path.cwd())
    host = re.search(r"^host: (\S+)", output("rustc", "-vV"), re.M)[1]
    name = f"gilt-{version}-{host}"
    if archive.name != name + ".tar.gz" or root.name != name:
        raise SystemExit(f"{archive.name}: expected package {name}")
    return {
        "name": "gilt",
        "version": version,
        "host": host,
        "revision": output("git", "rev-parse", "HEAD"),
        "rustc": output("rustc", "--version"),
        "cargo": output("cargo", "--version"),
        "lock_sha256": digest(Path("Cargo.lock")),
        "cargo_features": cargo_features(host),
        "runtime": runtime(root / "gilt", host),
        "prerequisites": {
            "help_skills_samples": [],
            "prove": ["z3"],
            "native": ["z3", "gcc", "as", "ld", "libc development files"],
            "native_llvm": ["z3", "clang", "ld", "libc development files"],
            "linux_x86_64_direct": ["z3"],
            "web": ["z3"],
            "wasm": ["z3"],
            "run_web_and_wasm_examples": ["node"],
            "bootstrap": ["sh", "gcc", "binutils", "libc development files",
                          "GNU coreutils", "sed", "cmp", "z3"],
        },
        "archive_sha256": digest(archive),
    }


def identity(archive, root):
    fields = manifest_fields(archive, root)
    expected = f"gilt {fields['version']}"
    actual = output(root / "gilt", "--version")
    if actual != expected:
        raise SystemExit(f"gilt --version: expected {expected}, got {actual}")
    return fields


def reject_path(name, data, category, offset):
    before = data[max(0, offset - 4):offset]
    after = data[offset:offset + 32]
    instruction = "movabs" if re.search(rb"[\x48-\x4f][\xb8-\xbf]\Z", before) else "other"

    def shape(chunk):
        return "".join(
            "/" if byte == 47 else "0" if byte == 0 else "x" if 32 <= byte <= 126 else "#"
            for byte in chunk
        )

    raise SystemExit(
        f"{name}: machine path in package ({category}, offset {offset}, "
        f"{instruction}, {shape(before)}|{shape(after)})"
    )


def inventory(root, writing):
    prefixes = {b"/home/", b"/Users/", b"/root/", b"/tmp/", b"/mnt/", b"/var/tmp/",
                b"/private/", b"/workspace/", b"/builds/"}
    directories = [Path.cwd(), Path.home()]
    if writing:
        directories.append(root.resolve().parent)
    for key in ("CARGO_HOME", "RUSTUP_HOME", "TMPDIR"):
        if os.environ.get(key):
            directories.append(Path(os.environ[key]).resolve())
    roots = [os.fsencode(path) for path in directories if path != Path("/")]
    configured_path = re.compile(rb"(?:" + b"|".join(map(re.escape, roots)) + rb")(?![\w.+~-])")
    entries = {}
    for path in sorted(root.rglob("*")):
        name = path.relative_to(root).as_posix()
        if name != "bootstrap" and name not in PACKAGE_FILES:
            raise SystemExit(f"{name}: unexpected entry")
        mode = path.lstat().st_mode
        entry = {"mode": stat.S_IMODE(mode)}
        if name == "bootstrap" and stat.S_ISDIR(mode):
            entry.update(type="directory", size=0)
        elif name in PACKAGE_FILES and stat.S_ISREG(mode):
            data = path.read_bytes()
            for prefix in sorted(prefixes):
                offset = data.find(prefix)
                if offset >= 0:
                    reject_path(name, data, "prefix", offset)
            if roots:
                for match in configured_path.finditer(data):
                    if not RUST_SOURCE.match(data, match.start()):
                        reject_path(name, data, "configured", match.start())
            for match in ABSOLUTE_PATH.finditer(data):
                start = match.start("path")
                if RUST_SOURCE.match(data, start) or RUNTIME_PATH.match(data, start):
                    continue
                if name == "gilt" and (
                    X86_MOVABS_PATH.match(data, start)
                    or LINKER_ARGUMENTS.match(data, start)
                    or data.startswith(PACKED_RUNTIME_STRINGS, start)
                ):
                    continue
                if name == "bootstrap/driver.c" and data.startswith(b'"/proc/self/fd/%d"', start - 1):
                    continue
                if (name == "bootstrap/driver.gilt" and data.endswith(b'"-x ir - -o ', 0, start)
                        and data.startswith(b'/proc/self/fd/1"', start)):
                    continue
                if name == "bootstrap/driver.gilt":
                    line = data.rfind(b"\n", 0, start) + 1
                    if (data[line:start].lstrip(b" \t") == b'print("install-name: '
                            and data.startswith(b'/usr/lib/libSystem.B.dylib");', start)):
                        continue
                reject_path(name, data, "absolute", start)
            entry.update(type="file", size=len(data), sha256=hashlib.sha256(data).hexdigest())
        else:
            raise SystemExit(f"{name}: unexpected file type")
        entries[name] = entry
    for name in sorted(PACKAGE_FILES - entries.keys()):
        raise SystemExit(f"{name}: missing entry")
    return entries


def compare(name, expected, actual):
    for field in sorted(expected.keys() | actual.keys()):
        if field not in actual or field not in expected or actual[field] != expected[field]:
            raise SystemExit(f"{name}: {field} mismatch")


def check_archive(archive, root, entries):
    remaining = entries.copy()
    with tarfile.open(archive, "r:gz") as package:
        for member in package:
            prefix, _, name = member.name.partition("/")
            if prefix != root.name or name not in remaining:
                raise SystemExit(f"{member.name}: unexpected entry")
            entry = remaining.pop(name)
            actual = {"mode": member.mode, "size": member.size}
            if member.isdir():
                actual["type"] = "directory"
            elif member.isfile():
                with package.extractfile(member) as stream:
                    actual.update(type="file", sha256=hashlib.file_digest(stream, "sha256").hexdigest())
            else:
                raise SystemExit(f"{name}: unexpected file type")
            if name == "LICENSE" and actual.get("sha256") != GPL3_SHA256:
                raise SystemExit("LICENSE: expected the complete GNU GPL version 3 text")
            compare(name, entry, actual)
    if remaining:
        raise SystemExit(f"{min(remaining)}: missing archive entry")


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("action", choices=["write", "check"])
    parser.add_argument("archive", type=Path)
    parser.add_argument("root", type=Path)
    args = parser.parse_args()
    path = Path(f"{args.archive}.json")
    entries = inventory(args.root, args.action == "write")
    if args.action == "check":
        saved = json.loads(path.read_bytes())
        recorded = saved.pop("entries")
        for name in sorted(recorded.keys() | entries.keys()):
            if name not in entries:
                raise SystemExit(f"{name}: missing entry")
            if name not in recorded:
                raise SystemExit(f"{name}: unexpected entry")
            compare(name, recorded[name], entries[name])
    manifest = identity(args.archive, args.root)
    check_archive(args.archive, args.root, entries)
    if args.action == "check":
        compare(path.name, saved, manifest)
    else:
        manifest["entries"] = entries
        path.write_text(json.dumps(manifest, indent=2, sort_keys=True) + "\n")


if __name__ == "__main__":
    try:
        main()
    except (ValueError, OSError, KeyError) as error:
        raise SystemExit(str(error))
