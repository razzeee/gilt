import json
from contextlib import contextmanager
from http.server import BaseHTTPRequestHandler, HTTPServer
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import threading
import unittest


class Reading(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.app = self.root / "reading"
        shutil.copytree(Path(__file__).resolve().parents[1] / "examples/reading", self.app)

    def test_policy(self):
        policy = self.app / "policy.gilt"
        good = policy.read_text()
        contracts = self.app / "policy.contracts.json"
        baseline = self.root / "contracts.json"
        baseline.write_text(json.dumps(json.loads(contracts.read_bytes())["contracts"]))
        bad = good.replace("{ value <= limit }", "{ value < limit }")
        for source, status in [(good, "passed"), (bad, "failed")]:
            policy.write_text(source)
            proof = subprocess.run(
                [os.environ["GILT"], "prove", policy, "--baseline", baseline, "--json"],
                capture_output=True,
            )
            result = json.loads(proof.stdout)
            self.assertEqual(result["status"], status, result)
            self.assertEqual(proof.returncode, int(status == "failed"))
            function, = result["functions"]
            self.assertEqual(function["counterexample_replayed"], status == "failed")
        self.reject_build("bad-policy")

    def reject_build(self, name):
        build = self.root / name
        rejected = subprocess.run(["sh", self.app / "build.sh", build], capture_output=True)
        self.assertNotEqual(rejected.returncode, 0)
        self.assertFalse((build / "io").exists())
        self.assertFalse((build / "run.py").exists())

    @contextmanager
    def mutation(self, file, old, new):
        path = self.app / file
        source = path.read_text()
        self.assertIn(old, source)
        try:
            path.write_text(source.replace(old, new))
            yield
        finally:
            path.write_text(source)

    def test_review(self):
        for file, old, new in [
            ("records.gilt", "string(32)", "string(33)"),
            ("io.gilt", "data,64", "data,65"),
            ("io.gilt", "file.replace", "file.create"),
            ("adapter.c", "gilt_json_release_config(&config)", "gilt_utf8_release(&config.storage)"),
        ]:
            with self.mutation(file, old, new):
                self.reject_build(old)

    def test_web_review(self):
        for file, old, new in [
            ("records.gilt", "string(32)", "string(33)"),
            ("browser.mjs", "512", "513"),
            ("policy.gilt", "{ value <= limit }", "{ value < limit }"),
        ]:
            with self.mutation(file, old, new):
                out = self.root / file
                run = subprocess.run(["sh", self.app / "build-web.sh", out], capture_output=True)
                self.assertNotEqual(run.returncode, 0)
                self.assertFalse(out.exists())

    def test_file_requires_native(self):
        gilt = os.environ["GILT"]
        io = self.app / "io.gilt"
        out = self.root / "unsupported"
        for args in [
            ["runtime", io, "--emit", "module"],
            ["build", io, "--target", "web", "--view", self.app / "records.gilt",
             "--baseline", self.app / "policy.contracts.json"],
        ]:
            with self.subTest(command=args[0]):
                run = subprocess.run([gilt, *args, "--out", out], capture_output=True)
                self.assertEqual(run.returncode, 1, run)
                self.assertFalse(out.exists())
                self.assertIn(b"runtime-target", run.stdout)
                self.assertIn(b"cannot use std.v1.file", run.stdout)
                self.assertIn(b"native C backend", run.stdout)
                if args[0] == "build":
                    error, = json.loads(run.stdout)["diagnostics"]
                    self.assertEqual(error["start"], io.read_bytes().index(b"file.read"))
                    self.assertEqual(error["end"], error["start"] + len("file"))
        help_text = subprocess.check_output([gilt, "--help"])
        self.assertIn(b"--view FILE", help_text)
        self.assertIn(b"std.v1.file", help_text)

    def test_adapters(self):
        requests = []

        class Service(BaseHTTPRequestHandler):
            def do_GET(self):
                requests.append(self.path)
                self.send_response(200)
                self.end_headers()
                if self.server.body is None:
                    self.connection.settimeout(5)
                    self.connection.recv(1)
                    return
                self.wfile.write(self.server.body)

        with HTTPServer(("127.0.0.1", 0), Service) as server:
            worker = threading.Thread(target=server.serve_forever)
            worker.start()
            try:
                self.exercise(server, requests)
            finally:
                server.shutdown()
                worker.join()

    def exercise(self, server, requests):
        build = self.root / "build"
        subprocess.run(["sh", self.app / "build.sh", build], check=True, stdout=subprocess.PIPE)
        web = self.root / "web"
        subprocess.run(["sh", self.app / "build-web.sh", web], check=True, stdout=subprocess.PIPE)
        host = json.loads((build / "io/build.json").read_bytes())
        self.assertEqual(host["evidence_kind"], "runtime-checks-only")
        self.assertEqual(host["required_services"], [
            "clock", "file_read", "file_replace", "http", "stdin", "stdout"
        ])
        config = self.root / "config"
        valid = b'{"limit":"9007199254740993"}'
        config.write_bytes(valid.ljust(64))
        report = self.root / "reports/latest"
        report.parent.mkdir()
        report.write_bytes(b"old" * 100)
        command = [sys.executable, build / "run.py", config, str(server.server_port), report]

        def browser(body, reason=None):
            run = subprocess.run(
                ["node", "--input-type=module", "-e", """
                    import {readFileSync} from "node:fs";
                    import {makeReport} from "./browser.mjs";
                    try {
                        process.stdout.write(makeReport(readFileSync(process.argv[1]), readFileSync(0)));
                    } catch (error) {
                        if (!(error instanceof TypeError)) throw error;
                        console.error(error.message);
                        if (error.cause) console.error(error.cause.message, error.cause.path);
                        process.exitCode = 2;
                    }
                """, config],
                cwd=web, input=body, capture_output=True, timeout=10,
            )
            if reason:
                self.assertEqual(run.returncode, 2, run.stderr)
                self.assertIn(reason, run.stderr)
                self.assertNotIn(b"privateAccount", run.stderr)
                self.assertEqual(run.stdout, b"")
            else:
                self.assertEqual(run.returncode, 0, run.stderr)
                self.assertEqual(run.stdout, report.read_bytes())

        server.body = b'{"value":"9007199254740993","label":"\\u6771"}'.ljust(512)
        subprocess.run(command, check=True, timeout=10)
        self.assertEqual(requests, ["/reading"])
        accepted = '{"accepted":true,"label":"東","value":"9007199254740993"}'.encode()
        self.assertEqual(report.read_bytes(), accepted)
        browser(server.body)
        self.assertEqual(json.loads(report.read_bytes()), {
            "accepted": True, "label": "東", "value": "9007199254740993"
        })

        def retained(reason, *prefix):
            failure = subprocess.run([*prefix, *command], capture_output=True, timeout=10)
            self.assertNotEqual(failure.returncode, 0)
            self.assertIn(reason, failure.stderr)
            self.assertEqual(report.read_bytes(), accepted)
            self.assertEqual(list(report.parent.iterdir()), [report])

        config.write_bytes(b'{"privateAccount":1}')
        browser(server.body, b"$[@1:17]")
        config.write_bytes(b'{"limit":1}')
        retained(b"Invalid configuration")
        browser(server.body, b"Invalid configuration")
        config.write_bytes(valid.ljust(65))
        retained(b"config failed")
        browser(server.body, b"Invalid configuration")
        self.assertEqual(requests, ["/reading"])
        config.write_bytes(valid)
        other = b'{"value":"9007199254740994","label":"outside"}'
        malformed = [
            other[:-1] + b',"value":"0"}',
            b'{"value":"18446744073709551616","label":"east"}',
            b'{"value":null,"label":"east"}',
            b'{"value":"0","label":""}',
            b'{"value":"0","label":"\\ud800"}',
            b'{"value":"0","label":"\xff"}',
            b'{"value":"0","label":"' + b"x" * 33 + b'"}',
        ]
        for server.body in malformed:
            with self.subTest(body=server.body):
                retained(b"Invalid reading")
                browser(server.body, b"Invalid reading")
        server.body = other.ljust(513)
        retained(b"response too large")
        browser(server.body, b"Invalid reading")
        server.body = None
        retained(b"timeout")
        server.body = other
        retained(b"write failed", "prlimit", "--fsize=8", "--")
        subprocess.run(command, check=True, timeout=10)
        self.assertEqual(requests, ["/reading"] * (5 + len(malformed)))
        self.assertEqual(json.loads(report.read_bytes()), {
            "accepted": False, "label": "outside", "value": "9007199254740994"
        })
        browser(server.body)
        config.write_bytes(b'{"limit":"18446744073709551615"}')
        subprocess.run(command, check=True, timeout=10)
        self.assertIs(json.loads(report.read_bytes())["accepted"], True)
        browser(server.body)
        server.body = b'{"value":"18446744073709551615","label":"west"}'
        subprocess.run(command, check=True, timeout=10)
        self.assertEqual(json.loads(report.read_bytes()), {
            "accepted": True, "label": "west", "value": "18446744073709551615"
        })
        browser(server.body)


if __name__ == "__main__":
    unittest.main()
