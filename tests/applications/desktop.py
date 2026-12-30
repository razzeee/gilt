import json
import subprocess
import time
from pathlib import Path

import gi

gi.require_version("Atspi", "2.0")
from gi.repository import Atspi, GLib

PREFERENCE = Path.home() / ".config/gilt/catalog/compact_view"
events = []


def wait(seconds):
    end = time.monotonic() + seconds
    while time.monotonic() < end:
        GLib.MainContext.default().iteration(False)
        time.sleep(.002)


def send(cmd, **args):
    Path("tmp").write_text(json.dumps(dict(cmd=cmd, **args)))
    Path("tmp").rename("request")
    reply = Path("reply")
    end = time.monotonic() + 8
    while not reply.exists():
        if time.monotonic() > end:
            raise TimeoutError((cmd, args))
        wait(.02)
    data = json.loads(reply.read_text())
    reply.unlink()
    if isinstance(data, str):
        raise RuntimeError(data)
    return data


def nodes(obj):
    yield obj
    for i in range(obj.get_child_count()):
        yield from nodes(obj.get_child_at_index(i))


def find(name, role=None):
    for obj in nodes(root):
        if obj.get_name() == name and (not role or obj.get_role() == role):
            return obj
    raise AssertionError((name, [(o.get_role_name(), o.get_name()) for o in nodes(root)]))


def state(obj, flag):
    return obj.get_state_set().contains(flag)


def key(code, modifier=None):
    if modifier:
        send("key", code=modifier, state=1)
    send("key", code=code, state=1)
    send("key", code=code, state=0)
    if modifier:
        send("key", code=modifier, state=0)
    wait(.12)


def click(obj):
    r = obj.get_extents(Atspi.CoordType.WINDOW)
    x, y, *_ = send("frame")
    send("move", x=x + r.x + r.width // 2, y=y + r.y + r.height // 2)
    wait(.1)
    send("button", state=1)
    send("button", state=0)
    wait(.2)


def announcement(text):
    end = time.monotonic() + 8
    while not events and time.monotonic() < end:
        wait(.02)
    assert events == [text], (events, text)
    events.clear()


def act(action, **args):
    global app, root
    if action == "open":
        events.clear()
        Path("advance").unlink(missing_ok=True)
        app = subprocess.Popen([f"/build/{args['project']}/native/program"])
        wait(1.5)
        send("activate", pid=app.pid)
        wait(.3)
        desktop = Atspi.get_desktop(0)
        root = next(o for o in map(desktop.get_child_at_index, range(desktop.get_child_count()))
                    if o.get_process_id() == app.pid)
        send("resize", width=320, height=600)
        wait(.4)
        assert send("frame")[2] == 320
    elif action == "advance":
        Path("advance").touch()
    elif action == "close":
        key(62, 56)
        assert app.wait(timeout=3) == 0
    elif action == "shot":
        send("shot", name=args["name"])
    elif action == "space":
        if args["name"] != "Tests passed":
            key(15)
        role = Atspi.Role.PUSH_BUTTON if args["name"] == "Publish" else Atspi.Role.SWITCH
        assert state(find(args["name"], role), Atspi.StateType.FOCUSED), args["name"]
        key(57)
    elif action == "check":
        completed, published = args["completed"], args["published"]
        for i, name in enumerate(args["switches"]):
            assert state(find(name, Atspi.Role.SWITCH), Atspi.StateType.CHECKED) == (i < completed)
        bar = find("Complete", Atspi.Role.PROGRESS_BAR)
        assert bar.get_current_value() / bar.get_maximum_value() == completed / 4
        assert state(find("Publish", Atspi.Role.PUSH_BUTTON), Atspi.StateType.SENSITIVE) == (completed == 4)
        assert any(o.get_name() == "Published" for o in nodes(root)) == published
        if completed:
            announcement("Published" if published else f"{completed} of 4")
    elif action == "click":
        role = Atspi.Role.SWITCH if args["name"] in ("Compact view", "Build signed") else Atspi.Role.PUSH_BUTTON
        click(find(args["name"], role))
    elif action == "compact":
        assert state(find("Compact view", Atspi.Role.SWITCH), Atspi.StateType.CHECKED) == args["checked"]
        if args["checked"]:
            assert list(PREFERENCE.parent.iterdir()) == [PREFERENCE]
            assert PREFERENCE.read_bytes() == b"1"
    elif action == "corrupt":
        PREFERENCE.write_bytes(b"1\n")
    elif action == "deny":
        PREFERENCE.unlink()
        PREFERENCE.mkdir()
    elif action == "writeError":
        announcement("Could not save Compact view.")
        find("Could not save Compact view.")
    elif action in ("submit", "edit", "draft"):
        field = find("Query", Atspi.Role.TEXT)
        if action != "draft":
            click(field)
            send("clipboard", text=args["query"])
            key(30, 29)
            key(47, 29)
        assert Atspi.Text.get_text(field, 0, -1) == args["query"]
        if action == "submit":
            key(28)
        assert state(field, Atspi.StateType.FOCUSED)
    elif action in ("status", "unchanged"):
        if action == "status":
            announcement(args["status"])
        else:
            wait(.15)
            assert not events, events
        find(args["status"])
        links = [o.get_name() for o in nodes(root) if o.get_role() == Atspi.Role.LINK]
        assert links == args["links"], links
    else:
        raise ValueError(action)


def event(e):
    if e.source.get_process_id() == app.pid:
        events.append(e.any_data)


wait(1)
send("move", x=650, y=520)
send("move", x=640, y=510)
for _ in range(40):
    if send("start"):
        break
    wait(.2)
else:
    raise TimeoutError("Shell startup")
Atspi.init()
listener = Atspi.EventListener.new(event)
listener.register("object:announcement")
