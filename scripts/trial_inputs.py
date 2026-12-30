from linux_manifest import BOOTSTRAP_FILES


TOOLS = set("""
gilt gilt-driver compiler project scan rules tables pure elf lower baseline samples
response report projects imperative preview editor rebuild modular driver
""".split())
EXTRAS = {"LICENSE", "examples/transfer.gilt", "examples/transfer.contracts.json",
          "examples/eligibility.gilt"}
RUNTIME = {"runtime.c", "native_io.c", "native_strings.c", "native_strings.h"}
INPUTS = (EXTRAS | {"VERSION", "bootstrap/capabilities.json", "skills/gilt-standalone/SKILL.md"}
          | {f"src/{name}" for name in RUNTIME}
          | {"src/runtime/http.c", "src/web/json.js"}
          | {f"bootstrap/{name}" for name in BOOTSTRAP_FILES if name not in RUNTIME | {"http.c", "json.js"}})


def host_description(floor):
    return (f"GNU/Linux x86-64, glibc {floor} or later, /proc/self/exe and /proc/self/fd. "
            "Solver and hash timeouts need pidfd_open.")
