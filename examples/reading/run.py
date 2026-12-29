import ctypes as c
from pathlib import Path
import subprocess
import sys


def main(config, port, report):
    if len(port) > 5 or not port.isascii() or not port.isdecimal() or not 1 <= int(port) <= 65535:
        raise SystemExit("Expected a loopback port between 1 and 65535")
    root = Path(__file__).resolve().parent
    io = root / "io/program"
    adapter = c.CDLL(str(root / "adapter.so"))
    adapter.decode_limit.argtypes = [c.c_char_p, c.c_size_t, c.POINTER(c.c_uint64)]
    adapter.make_report.argtypes = [
        c.c_char_p, c.c_size_t, c.c_uint64, c.c_void_p, c.c_size_t
    ]
    adapter.make_report.restype = c.c_size_t
    limit = c.c_uint64()
    data = subprocess.check_output([io, "config", config])
    if not adapter.decode_limit(data, len(data), c.byref(limit)):
        raise SystemExit("Invalid configuration")
    body = subprocess.check_output([io, "fetch", f"http://127.0.0.1:{int(port)}/reading"])
    output = c.create_string_buffer(512)
    size = adapter.make_report(body, len(body), limit, output, len(output))
    if not size:
        raise SystemExit("Invalid reading or report")
    subprocess.run(
        [io, "replace", report, str(size)], input=output.raw[:size],
        stdout=subprocess.PIPE, restore_signals=False, check=True,
    )


if __name__ == "__main__":
    if len(sys.argv) != 4:
        raise SystemExit("Usage: run.py CONFIG PORT REPORT")
    try:
        main(*sys.argv[1:])
    except subprocess.CalledProcessError as error:
        messages = {
            b"GET_TIMEOUT\n": "timeout",
            b"GET_LIMIT\n": "response too large",
            b"REPLACE_WRITE\n": "write failed",
            b"REPLACE_UNCERTAIN\n": "check report before retrying",
        }
        if error.stdout in messages:
            raise SystemExit(messages[error.stdout]) from None
        raise SystemExit(f"{error.cmd[1]} failed") from None
