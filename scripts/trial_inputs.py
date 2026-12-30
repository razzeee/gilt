import re

from linux_manifest import BOOTSTRAP_SOURCES


GLIBC_MIN = "2.44"
TOOLS = set("""
gilt gilt-driver compiler project scan rules tables pure elf lower baseline samples
response report projects imperative preview editor rebuild modular driver
""".split())
EXTRAS = {"LICENSE", "examples/transfer.gilt", "examples/transfer.contracts.json",
          "examples/eligibility.gilt"}
INPUTS = (EXTRAS | {"VERSION", "bootstrap/capabilities.json", "skills/gilt-standalone/SKILL.md"}
          | set(BOOTSTRAP_SOURCES.values()))


def host_description():
    return (f"GNU/Linux x86-64, glibc {GLIBC_MIN} or later, /proc/self/exe and /proc/self/fd. "
            "Solver and hash timeouts need pidfd_open.")


def check_runtime(runtime):
    if runtime.get("glibc_min") != GLIBC_MIN:
        raise ValueError(f"expected reviewed glibc minimum {GLIBC_MIN}")
    required = runtime.get("glibc_required")
    if not isinstance(required, str) or not re.fullmatch(r"[0-9]+(?:\.[0-9]+)+", required):
        raise ValueError("expected measured glibc requirement")
    if tuple(map(int, required.split("."))) > tuple(map(int, GLIBC_MIN.split("."))):
        raise ValueError(f"binary requires glibc {required}, above supported minimum {GLIBC_MIN}")
