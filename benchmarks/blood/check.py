import ctypes
import itertools
import json
from pathlib import Path
import subprocess
import sys


def cases():
    for active, retry, failed in itertools.product(range(2), repeat=3):
        for epoch, ticket in itertools.product(range(256), repeat=2):
            expected = active and (epoch != ticket or retry if failed else epoch == ticket)
            yield "search", (active, epoch, ticket, retry, failed), int(expected)
    maximum = 2**64 - 1
    for sender, recipient, amount in itertools.product([0, 1, 7, maximum-1, maximum], repeat=3):
        for authorized in range(2):
            accepted = authorized and sender >= amount and recipient + amount <= maximum
            pair = (sender-amount, recipient+amount) if accepted else (sender, recipient)
            for field, value in enumerate(pair):
                yield "balances", (sender, recipient, amount, authorized, field), value


folder = Path(sys.argv[1]).resolve()
lib = ctypes.CDLL(str(folder / "native.so"))
lib.search.argtypes = [ctypes.c_uint8]*5
lib.search.restype = ctypes.c_uint8
lib.balances.argtypes = [ctypes.c_uint64]*3 + [ctypes.c_uint8]*2
lib.balances.restype = ctypes.c_uint64
counts = {"search": 0, "balances": 0}
for name, args, expected in cases():
    actual = getattr(lib, name)(*args)
    if lib.blood_last_trap_code() or actual != expected:
        raise ValueError((name, args, expected, actual))
    counts[name] += 1
print("native", counts)
rows = [[*map(str, args), str(value)] for name, args, value in cases() if name == "balances"]
subprocess.run(["node", str(Path(__file__).with_name("check.mjs")), str(folder / "policies.wasm")],
               input=json.dumps(rows), text=True, check=True)
