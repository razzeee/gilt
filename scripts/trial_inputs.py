from linux_manifest import BOOTSTRAP_SOURCES


TOOLS = set("""
gilt gilt-driver compiler project scan rules tables pure elf lower baseline samples
response report projects imperative preview editor rebuild modular driver
""".split())
EXTRAS = {"LICENSE", "examples/transfer.gilt", "examples/transfer.contracts.json",
          "examples/eligibility.gilt"}
INPUTS = (EXTRAS | {"VERSION", "bootstrap/capabilities.json", "skills/gilt-standalone/SKILL.md"}
          | set(BOOTSTRAP_SOURCES.values()))


def host_description(floor):
    return (f"GNU/Linux x86-64, glibc {floor} or later, /proc/self/exe and /proc/self/fd. "
            "Solver and hash timeouts need pidfd_open.")
