import signal
import socket
import subprocess
import time
from pathlib import Path


def rgba(width, height, rows):
    return png(width, height, 8, 6, rows)


def no_connection(listener):
    listener.setblocking(False)
    try:
        listener.accept()
    except BlockingIOError:
        return
    raise AssertionError("unexpected connection")


image = Path("input.png")
valid = rgba(2, 2, bytes.fromhex("00 12ab0300 12ab0301 00 12ab03fe 12ab03ff"))
frame = b"PX 10 99 12ab0301\nPX 9 100 12ab03fe\nPX 10 100 12ab03\n"
image.write_bytes(valid)
with socket.create_server(("127.0.0.1", 0)) as listener:
    port = str(listener.getsockname()[1])
    command = ["build/program", str(image), "127.0.0.1", port, "9", "99"]
    for passes in (1, 3):
        subprocess.run(command + [str(passes)], check=True, timeout=10, env={"PATH": ""})
        listener.settimeout(2)
        with listener.accept()[0] as peer:
            peer.settimeout(2)
            with peer.makefile("rb") as stream:
                assert stream.read() == frame * passes
        no_connection(listener)

    image.write_bytes(rgba(1, 1, bytes(5)))
    subprocess.run(command + ["0"], check=True, timeout=5)
    no_connection(listener)

    def reject(data, message, args=command):
        image.write_bytes(data)
        result = subprocess.run(args + ["1"], capture_output=True, timeout=10)
        assert result.returncode == 2 and message in result.stdout, result
        no_connection(listener)

    reject(valid[:-1] + bytes([valid[-1] ^ 1]), b"invalid PNG")
    reject(png(1, 1, 8, 3, b"\0\1", chunk(b"PLTE", b"\xff\0\0")), b"invalid PNG")
    subprocess.run(["gcc", "-shared", "-fPIC", "-x", "c", "-", "-o", "sealed.so"],
                   check=True, input=b"""
#include <sys/syscall.h>
#include <unistd.h>
int memfd_create(const char *name, unsigned flags) {
    return syscall(SYS_memfd_create, name, 0);
}
""")
    image.write_bytes(valid)
    failed = subprocess.run(command + ["1"], env={"LD_PRELOAD": "./sealed.so"},
                            capture_output=True, timeout=5)
    assert failed.returncode == 2 and b"prepare" in failed.stdout, failed
    assert b"smaller" not in failed.stdout
    no_connection(listener)
    reject(valid, b"coordinates", command[:4] + [str(2**64 - 1), "0"])
    row = b"\0" + b"\xff" * (2048 * 4)
    reject(rgba(2048, 2048, row * 2048), b"64 MiB limit")
    reject(valid, b"port", command[:3] + ["65536", "0", "0"])
    reject(valid, b"numeric", command[:2] + ["localhost"] + command[3:])

    with socket.socket() as unavailable:
        unavailable.bind(("127.0.0.1", 0))
        refused = command.copy()
        refused[3] = str(unavailable.getsockname()[1])
        reject(valid, b"refused", refused)

    def continuous(stop):
        listener.settimeout(5)
        with subprocess.Popen(
            command + ["0"], stdout=subprocess.PIPE, stderr=subprocess.PIPE
        ) as client:
            try:
                with listener.accept()[0] as peer:
                    peer.settimeout(5)
                    with peer.makefile("rb") as stream:
                        assert stream.read(len(frame) * 3) == frame * 3
                    if stop:
                        client.send_signal(signal.SIGINT)
                        assert client.wait(timeout=5) == -signal.SIGINT
                    else:
                        peer.setsockopt(socket.SOL_SOCKET, socket.SO_LINGER, struct.pack("ii", 1, 0))
                if not stop:
                    output, _ = client.communicate(timeout=5)
                    assert client.returncode == 2 and b"bytes accepted" in output, output
            finally:
                client.kill()
        no_connection(listener)

    continuous(True)
    continuous(False)

    image.write_bytes(rgba(1024, 512, (b"\0" + b"\xff" * 4096) * 512))
    opaque = b"".join(
        f"PX {x} {y} ffffff\n".encode() for y in range(99, 611) for x in range(9, 1033)
    )
    listener.setsockopt(socket.SOL_SOCKET, socket.SO_RCVBUF, 131072)
    listener.settimeout(5)
    with subprocess.Popen(command + ["3"]) as client:
        try:
            with listener.accept()[0] as peer:
                peer.settimeout(8)
                with peer.makefile("rb") as stream:
                    for _ in range(3):
                        time.sleep(3.6)
                        assert stream.read(len(opaque)) == opaque
                    assert stream.read() == b""
            assert client.wait(timeout=5) == 0
        finally:
            client.kill()
    no_connection(listener)
