import os
import select
import socket
import ssl
import subprocess
import time


def identity(name, ip):
    subprocess.run(
        [
            "openssl", "req", "-x509", "-newkey", "ec",
            "-pkeyopt", "ec_paramgen_curve:prime256v1", "-nodes", "-days", "1",
            "-subj", "/CN=fixture", "-addext", f"subjectAltName=IP:{ip}",
            "-out", f"{name}.pem", "-keyout", f"{name}.key",
        ],
        check=True,
    )
    context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    context.load_cert_chain(f"{name}.pem", f"{name}.key")
    return context


def fetch(context, response=None):
    with socket.create_server(("127.0.0.1", 0)) as server:
        server.settimeout(3)
        url = f"https://127.0.0.1:{server.getsockname()[1]}/reading"
        with subprocess.Popen(
            ["./app", url, "4", "256", "2000", "3000000000"],
            stdout=subprocess.PIPE, stderr=subprocess.PIPE,
        ) as client:
            sock, _ = server.accept()
            with sock:
                sock.settimeout(3)
                try:
                    with context.wrap_socket(sock, server_side=True) as tls:
                        if response is None:
                            assert not tls.recv(1)
                        else:
                            with tls.makefile("rb") as stream:
                                assert stream.readline() == b"GET /reading HTTP/1.1\r\n"
                                while stream.readline().strip():
                                    pass
                            tls.sendall(response)
                except (ssl.SSLError, ConnectionError):
                    if response is not None:
                        raise
            stdout, stderr = client.communicate(timeout=4)
            assert client.returncode == 0 and not stderr, (client.returncode, stderr)
            assert_no_connection(server)
            return list(map(int, stdout.split()))


def assert_no_connection(server):
    assert not select.select([server], [], [], 0)[0]


def stalled_handshakes(control, expected_error):
    with socket.create_server(("127.0.0.1", 0)) as server:
        server.settimeout(3)
        url = f"https://127.0.0.1:{server.getsockname()[1]}/reading"
        start = time.monotonic()
        with subprocess.Popen(
            ["./app", url, "4", "256", "250", "5000000000", control],
            pass_fds=(server.fileno(),),
            stdout=subprocess.PIPE, stderr=subprocess.PIPE,
        ) as client:
            for _ in range(2):
                sock, _ = server.accept()
                with sock:
                    sock.settimeout(3)
                    assert sock.recv(1) == b"\x16"
                    while sock.recv(4096):
                        pass
                    elapsed = time.monotonic() - start
                    assert 0.15 <= elapsed < 2.5, elapsed
                    start = time.monotonic()
            stdout, stderr = client.communicate(timeout=3)
            assert client.returncode == int(bool(expected_error)), (client.returncode, stderr)
            assert stderr == expected_error, stderr
            timeout = [0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0]
            assert list(map(int, stdout.split())) == timeout * 2, stdout
            assert_no_connection(server)


os.mkdir("empty")
trusted = identity("trusted", "127.0.0.1")
stalled_handshakes("hold-budget", b"I/O budget changed\n")
stalled_handshakes("hold-fd", b"descriptor count changed\n")
stalled_handshakes("normal", b"")
ok = b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nOK"
assert fetch(trusted, ok) == [1, 200, 2, 0, 0, 0, 0, 0, 79, 75, 0, 0, 0]

with socket.create_server(("127.0.0.1", 0)) as target:
    address = f"127.0.0.1:{target.getsockname()[1]}"
    redirect = (
        f"HTTP/1.1 302 Found\r\nLocation: https://{address}/next\r\n"
        "Content-Length: 0\r\n\r\n"
    )
    assert fetch(trusted, redirect.encode())[:8] == [0, 302, 0, 1, 0, 0, 0, 0]
    assert_no_connection(target)
    for url in [
        f"http://127.0.0.1:80@{address}/",
        f"http://127.1:{target.getsockname()[1]}/",
        f"ftp://{address}/",
        f"https:///{address}/",
        f"https://user@{address}/",
    ]:
        result = subprocess.run(
            ["./app", url, "4", "256", "2000", "3000000000"],
            check=True, capture_output=True, timeout=4,
        )
        assert_no_connection(target)
        assert list(map(int, result.stdout.split()))[:8] == [0, 0, 0, 0, 0, 1, 0, 0], url

transport_error = [0, 0, 0, 0, 1, 0, 0, 0]
assert fetch(identity("unknown", "127.0.0.1"))[:8] == transport_error
assert fetch(identity("trusted", "127.0.0.2"))[:8] == transport_error
