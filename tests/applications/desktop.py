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


def send(*args):
    Path("tmp").write_text(json.dumps(args))
    Path("tmp").rename("request")
    reply = Path("reply")
    end = time.monotonic() + 8
    while not reply.exists():
        if time.monotonic() > end:
            raise TimeoutError(args)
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
        send("key", modifier, 1)
    send("key", code, 1)
    send("key", code, 0)
    if modifier:
        send("key", modifier, 0)
    wait(.12)


def click(obj):
    r = obj.get_extents(Atspi.CoordType.WINDOW)
    x, y, *_ = send("frame")
    send("move", x + r.x + r.width // 2, y + r.y + r.height // 2)
    wait(.1)
    send("button", 1)
    send("button", 0)
    wait(.2)


def announcement(text):
    end = time.monotonic() + 8
    while not events and time.monotonic() < end:
        wait(.02)
    assert events == [text], (events, text)
    events.clear()


def act(action, value=None, expected=None, published=None):
    global app, root
    if action == "open":
        events.clear()
        Path("advance").unlink(missing_ok=True)
        app = subprocess.Popen([f"/build/{value}/native/program"])
        wait(1.5)
        send("activate", app.pid)
        wait(.3)
        desktop = Atspi.get_desktop(0)
        root = next(o for o in map(desktop.get_child_at_index, range(desktop.get_child_count()))
                    if o.get_process_id() == app.pid)
        send("resize", 320, 600)
        wait(.4)
        assert send("frame")[2] == 320
    elif action == "advance":
        Path("advance").touch()
    elif action == "close":
        key(62, 56)
        assert app.wait(timeout=3) == 0
    elif action == "shot":
        send("shot", value)
    elif action == "space":
        if value != "Tests passed":
            key(15)
        role = Atspi.Role.PUSH_BUTTON if value == "Publish" else Atspi.Role.SWITCH
        assert state(find(value, role), Atspi.StateType.FOCUSED), value
        key(57)
    elif action == "check":
        for i, name in enumerate(value):
            assert state(find(name, Atspi.Role.SWITCH), Atspi.StateType.CHECKED) == (i < expected)
        bar = find("Complete", Atspi.Role.PROGRESS_BAR)
        assert bar.get_current_value() / bar.get_maximum_value() == expected / 4
        assert state(find("Publish", Atspi.Role.PUSH_BUTTON), Atspi.StateType.SENSITIVE) == (expected == 4)
        assert any(o.get_name() == "Published" for o in nodes(root)) == published
        if expected:
            announcement("Published" if published else f"{expected} of 4")
    elif action == "click":
        role = Atspi.Role.SWITCH if value in ("Compact view", "Build signed") else Atspi.Role.PUSH_BUTTON
        click(find(value, role))
    elif action == "compact":
        assert state(find("Compact view", Atspi.Role.SWITCH), Atspi.StateType.CHECKED) == value
        if value:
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
            send("clipboard", value)
            key(30, 29)
            key(47, 29)
        assert Atspi.Text.get_text(field, 0, -1) == value
        if action == "submit":
            key(28)
        assert state(field, Atspi.StateType.FOCUSED)
    elif action in ("status", "unchanged"):
        if action == "status":
            announcement(value)
        else:
            wait(.15)
            assert not events, events
        find(value)
        links = [o.get_name() for o in nodes(root) if o.get_role() == Atspi.Role.LINK]
        assert links == expected, links
    else:
        raise ValueError(action)


def event(e):
    if e.source.get_process_id() == app.pid:
        events.append(e.any_data)


wait(1)
send("move", 650, 520)
send("move", 640, 510)
for _ in range(40):
    if send("start"):
        break
    wait(.2)
else:
    raise TimeoutError("Shell startup")
Atspi.init()
listener = Atspi.EventListener.new(event)
listener.register("object:announcement")
