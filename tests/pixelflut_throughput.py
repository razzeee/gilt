import os
from pathlib import Path
import shutil
import signal
import socket
from statistics import median
import subprocess
import sys
import tempfile
from time import monotonic

from PIL import Image


HOST = "127.0.0.1"
PASSES = 20
ROUNDS = 9


def fixture(path, sparse):
    image = Image.new("RGBA", (1920, 1080))
    expected = bytearray()
    for y in range(image.height):
        for x in range(image.width):
            if sparse and (x + y) % 16:
                continue
            rgb = (x % 256, y % 256, (x ^ y) % 256)
            image.putpixel((x, y), (*rgb, 127 if sparse else 255))
            color = bytes(rgb).hex() + ("7f" if sparse else "")
            expected.extend(f"PX {100+x} {50+y} {color}\n".encode())
    image.save(path)
    return memoryview(expected)


def trial(command, frame, check, report):
    buf = bytearray(1024 * 1024)
    total = len(frame) * PASSES
    with socket.create_server((HOST, 0)) as listener:
        listener.settimeout(15)
        args = ["/usr/bin/time", "-o", str(report), "-f", "%M"]
        args.extend(s.replace("{port}", str(listener.getsockname()[1])) for s in command)
        start = monotonic()
        with subprocess.Popen(args, start_new_session=True) as child:
            try:
                with listener.accept()[0] as peer:
                    ready = monotonic()
                    peer.settimeout(15)
                    received = 0
                    while received < total:
                        offset = received % len(frame)
                        limit = min(len(buf), len(frame) - offset) if check else len(buf)
                        n = peer.recv_into(buf, limit)
                        if not n:
                            raise AssertionError(f"short stream at {received}/{total}")
                        if check and buf[:n] != frame[offset:offset + n]:
                            raise AssertionError(f"wrong bytes after {received}")
                        received += n
                    end = monotonic()
                    if received != total or peer.recv(1):
                        raise AssertionError("surplus bytes")
                _, status, usage = os.wait4(child.pid, 0)
                child.returncode = os.waitstatus_to_exitcode(status)
                if child.returncode:
                    raise subprocess.CalledProcessError(child.returncode, args)
            finally:
                if child.returncode is None:
                    os.killpg(child.pid, signal.SIGKILL)
    return ((ready - start) * 1000, total / (end - ready) / 1e9,
            (usage.ru_utime + usage.ru_stime) * 1000, int(report.read_text()) / 1024)


def compare(clients, root, sender_cpu):
    cases = {}
    report = root / "rss"
    for name in ("opaque", "sparse"):
        image = root / f"{name}.png"
        frame = fixture(image, name == "sparse")
        print(name, len(frame), "bytes/pass")
        for variant, command in clients.items():
            args = ["taskset", "-c", sender_cpu]
            args.extend(s.replace("{image}", str(image)) for s in command)
            trial(args, frame, True, report)
            cases[name, variant] = args, frame, []
    print("image path cold_ms GB/s cpu_ms peak_MiB")
    keys = list(cases)
    for i in range(ROUNDS):
        for key in keys[i:] + keys[:i]:
            args, frame, samples = cases[key]
            samples.append(trial(args, frame, False, report))
    for key, (_, _, samples) in cases.items():
        print(*key, *(f"{median(column):.3f}" for column in zip(*samples)))


def build(root, gilt, snapshot):
    subprocess.run([gilt, "runtime", snapshot / "encode.gilt", "--out", root / "encoder"],
                   check=True, stdout=subprocess.DEVNULL)
    clients = {"python": [sys.executable, str(snapshot / "send.py"), HOST, "{image}",
                          "--port", "{port}", "--x", "100", "--y", "50",
                          "--passes", str(PASSES), "--encoder", str(root / "encoder/program")]}
    for package in ("png", "pixelflut"):
        shutil.copytree(package, root / package)
    shutil.copy("gilt.json", root)
    source = Path("main.gilt").read_text()
    wrapper = root / "gcc"
    wrapper.write_text('#!/bin/sh\nexec "$REAL_GCC" -DGILT_DISABLE_SENDFILE "$@"\n')
    wrapper.chmod(0o700)
    for variant in ("sendfile", "create", "fallback"):
        text = source
        if variant == "create":
            text = text.replace("store.memfd(", "store.create(")
        count = "sent.count" if variant == "sendfile" else "0"
        marker = "if sent.ok {"
        if text.count(marker) != 1:
            raise ValueError("cannot instrument the TCP write")
        (root / "main.gilt").write_text(text.replace(
            marker, marker + f" assert(sent.count == written && sent.sendfile_count == {count});"
        ))
        env = os.environ.copy()
        if variant == "fallback":
            env["REAL_GCC"] = shutil.which("gcc")
            env["PATH"] = f"{root}:{env['PATH']}"
        subprocess.run([gilt, "runtime", "main.gilt", "--out", variant],
                       cwd=root, env=env, check=True, stdout=subprocess.DEVNULL)
        clients[variant] = [str(root / variant / "program"), "{image}", HOST, "{port}",
                            "100", "50", str(PASSES)]
    return clients


if __name__ == "__main__":
    gilt, snapshot, receiver, sender = sys.argv[1:]
    os.sched_setaffinity(0, {int(receiver)})
    with tempfile.TemporaryDirectory() as work:
        directory = Path(work)
        clients = build(directory, Path(gilt).resolve(), Path(snapshot).resolve())
        compare(clients, directory, sender)
