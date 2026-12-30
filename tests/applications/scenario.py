import json
import select
import subprocess
import sys
import threading
from collections import namedtuple
from functools import partial
from http.server import BaseHTTPRequestHandler, SimpleHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from queue import Queue
from urllib.parse import parse_qs, urlsplit

HERE = Path(__file__).resolve().parent
REQUESTS = Queue()
Request = namedtuple("Request", "query reply closed")
SWITCHES = ["Tests passed", "Docs updated", "Changes reviewed", "Build signed"]
TERM = "東京 & e\u0301"
TITLE = "東京 <Tokyo> & its gardens"


class Service(BaseHTTPRequestHandler):
    def log_message(self, fmt, *args):
        pass

    def do_GET(self):
        url = urlsplit(self.path)
        assert url.path == "/search"
        query = parse_qs(url.query)["query"][0]
        reply = Queue()
        closed = threading.Event()
        REQUESTS.put(Request(query, reply, closed))
        code, body = reply.get(timeout=15)
        if select.select([self.connection], [], [], 2 if code is None else 0)[0]:
            if not self.connection.recv(1):
                closed.set()
        try:
            self.send_response(code or 200)
            self.send_header("Access-Control-Allow-Origin", "*")
            self.send_header("Content-Type", "application/json")
            self.end_headers()
            self.wfile.write(body)
        except ConnectionError:
            pass


def serve(port, handler):
    server = ThreadingHTTPServer(("127.0.0.1", port), handler)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    return server.server_port


def scenario(act):
    def step(action, **args):
        print(action, args, flush=True)
        act(action, **args)

    step("open", project="checklist")
    step("check", switches=SWITCHES, completed=0, published=False)
    for count, name in enumerate(SWITCHES, 1):
        step("space", name=name)
        step("check", switches=SWITCHES, completed=count, published=False)
    step("shot", name="complete")
    step("space", name="Publish")
    step("check", switches=SWITCHES, completed=4, published=True)
    step("shot", name="published")
    step("click", name="Build signed")
    step("check", switches=SWITCHES, completed=3, published=False)
    step("close")
    step("open", project="catalog")
    step("compact", checked=False)
    step("submit", query="東京")
    step("status", status="Books matching 東京", links=[TITLE])
    step("shot", name="local")
    step("submit", query="missing")
    step("status", status="No books match missing.", links=[])
    step("click", name="Compact view")
    step("compact", checked=True)
    step("close")
    step("open", project="catalog")
    step("compact", checked=True)
    step("corrupt")
    step("close")
    step("open", project="catalog")
    step("compact", checked=False)
    step("deny")
    step("click", name="Compact view")
    step("writeError")
    step("submit", query="Paris")
    step("status", status="Books matching Paris", links=["Café de Flore, Paris"])
    step("close")

    calls = []
    accepted = "Books matching " + TERM
    row = json.dumps({"rows": [{"id": "18446744073709551615", "title": TITLE,
                                "href": "https://example.org/"}]}).encode()
    empty = b'{"rows":[]}'

    def start(term, previous=accepted, retry=False):
        if retry:
            step("click", name="Retry")
        else:
            step("submit", query=term)
        request = REQUESTS.get(timeout=4)
        assert request.query == term, (request.query, term)
        calls.append(request.query)
        suffix = " " + previous if previous else ""
        step("status", status=f"Searching for {term}." + suffix,
             links=[TITLE] if previous == accepted else [])
        return request

    def release(request, body):
        request.reply.put((None, body))
        assert request.closed.wait(3), "Canceled HTTP connection still open"

    step("open", project="live")
    for index, body in enumerate((empty, b"{")):
        previous = accepted if index else ""
        old = start(f"old{index}", previous)
        start(TERM, previous).reply.put((200, row))
        step("status", status=accepted, links=[TITLE])
        release(old, body)
        step("unchanged", status=accepted, links=[TITLE])
    pending = start("slow")
    step("shot", name="loading")
    step("click", name="Cancel")
    release(pending, empty)
    step("status", status=accepted, links=[TITLE])
    error = "Could not load books for bad. Try again. " + accepted
    blank = b'{"rows":[{"id":"1","title":"\\u00a0","href":"https://example.org/"}]}'
    extra = b'{"rows":[],"ignored":"\\u0000"}'
    malformed = json.loads((HERE / "malformed.json").read_text())
    failures = ((503, empty), (200, b'{"rows":[{}]}'), (200, empty.ljust(513)),
                (200, blank), (200, extra), *((200, body.encode()) for body in malformed.values()), None)
    for index, response in enumerate(failures):
        request = start("bad", retry=index > 0)
        if response:
            request.reply.put(response)
        step("status", status=error, links=[TITLE])
        if response is None:
            release(request, empty)
        if index == 0:
            step("shot", name="error")
            step("edit", query="draft")
    late = start("bad", retry=True)
    step("advance")
    late.reply.put((200, empty))
    step("status", status=error, links=[TITLE])
    start("bad", retry=True).reply.put((200, empty))
    step("status", status="No books match bad.", links=[])
    step("draft", query="draft")
    pending = start("close", "No books match bad.")
    step("close")
    release(pending, row)
    step("open", project="live")
    start("again", "").reply.put((200, empty))
    step("status", status="No books match again.", links=[])
    step("close")
    assert REQUESTS.empty(), "Unexpected extra request"
    assert len(calls) == 20
    print(len(calls), "requests", calls)


def web():
    port = serve(0, partial(SimpleHTTPRequestHandler, directory="../build"))
    with subprocess.Popen(["node", HERE / "web.cjs", str(port)], text=True,
                          stdin=subprocess.PIPE, stdout=subprocess.PIPE) as browser:
        def act(action, **args):
            print(json.dumps(dict(action=action, **args)), file=browser.stdin, flush=True)
            assert browser.stdout.readline().strip() == "ok", action

        scenario(act)
        browser.stdin.close()
        assert browser.wait(timeout=10) == 0
    subprocess.run(["node", HERE.parent / "catalog-server.mjs", "../build/catalog/server"], check=True)
    print("Script-free HTTP checks passed")


if __name__ == "__main__":
    if not __debug__:
        sys.exit("Run the checks with Python assertions enabled")
    serve(18882, Service)
    if sys.argv[1:] == ["native"]:
        from desktop import act
        scenario(act)
    else:
        web()
