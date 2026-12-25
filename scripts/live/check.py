"""Checks on the real macOS desktop that an AI can work in a covered window while its owner works in another.

It opens two small windows of its own, puts one over the other, and acts only in those two. The first part never
touches the pointer or the app in front, and proves that. The second part uses the real mouse and keyboard, and
asks before each step whether the place belongs to one of its windows. It closes both windows at the end, takes
less than a minute, and prints one line for each check. Leave the mouse and the keyboard alone while it runs.

    python3 scripts/live/check.py --engine target/Eyeline.app

starts an engine of its own for this, on a free port and with an empty home folder, and ends it afterwards. An engine
in an app of its own has the permissions that macOS gave to that app, if it is signed the same way (see
scripts/macos-app.sh). A plain program, such as target/debug/eyeline, counts as part of the app that runs this script,
so that app needs the permissions for Accessibility and for the screen. Since macOS 27.3 the owner can also limit it
to chosen apps, under Privacy & Security > System & App Protection Override. To use an engine that runs already,
started with --allow-input:

    EYELINE_TOKEN=TOKEN python3 scripts/live/check.py --url http://127.0.0.1:7979

    --browser Helium

adds a third part, and is off unless it is asked for: two tabs with a test page of our own in that browser, which has
to be open. It uses these two tabs only, covers the window meanwhile, closes them again, and measures what it costs the
browser to tell what its pages hold.

`--build DIR` only compiles the test windows into DIR.
"""
import argparse
import contextlib
import ctypes
import json
import os
import pathlib
import plistlib
import queue
import socket
import statistics
import subprocess
import sys
import tempfile
import threading
import time
import urllib.request
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

HERE = pathlib.Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[1] / "clients" / "python"))
from eyeline import Eyeline, EyelineError  # noqa: E402

FIRST = ("Eyeline Test Window", "app.eyeline.test-window")
COVER = ("Eyeline Cover Window", "app.eyeline.cover-window")
KEYS, BUTTONS = 0, 1
COUNTED = 0.6  # macOS counts a press up to about 0.45 s late


class Point(ctypes.Structure):
    _fields_ = [("x", ctypes.c_double), ("y", ctypes.c_double)]


GRAPHICS = ctypes.CDLL("/System/Library/Frameworks/CoreGraphics.framework/CoreGraphics")
FOUNDATION = ctypes.CDLL("/System/Library/Frameworks/CoreFoundation.framework/CoreFoundation")
GRAPHICS.CGEventCreate.restype = ctypes.c_void_p
GRAPHICS.CGEventCreate.argtypes = [ctypes.c_void_p]
GRAPHICS.CGEventGetLocation.restype = Point
GRAPHICS.CGEventGetLocation.argtypes = [ctypes.c_void_p]
FOUNDATION.CFRelease.argtypes = [ctypes.c_void_p]


def pointer() -> tuple[float, float]:
    event = GRAPHICS.CGEventCreate(None)
    at = GRAPHICS.CGEventGetLocation(event)
    FOUNDATION.CFRelease(event)
    return at.x, at.y


def presses() -> tuple[int, int]:
    """How often a key and a mouse button went down, asked the way `presses` in src/apps/macos.rs does."""
    key, *buttons = (GRAPHICS.CGEventSourceCounterForEventType(1, kind) for kind in (10, 1, 3, 25))
    return key, sum(buttons)


def near(a, b, pixels: float = 1.5) -> bool:
    return abs(a[0] - b[0]) <= pixels and abs(a[1] - b[1]) <= pixels


def until(condition, seconds: float = 1.0) -> bool:
    end = time.monotonic() + seconds
    while time.monotonic() < end:
        if condition():
            return True
        time.sleep(0.01)
    return bool(condition())


def colour_at(jpeg: bytes, x: float, y: float) -> tuple[int, int, int]:
    with tempfile.TemporaryDirectory() as folder:
        (there := pathlib.Path(folder) / "picture.jpg").write_bytes(jpeg)
        subprocess.run(["sips", "-s", "format", "bmp", str(there), "--out", f"{there}.bmp"], check=True, stdout=subprocess.DEVNULL)
        raw = pathlib.Path(f"{there}.bmp").read_bytes()
    start, width, height, bits = (int.from_bytes(raw[at:at + size], "little", signed=True) for at, size in ((10, 4), (18, 4), (22, 4), (28, 2)))
    row = (width * bits // 8 + 3) // 4 * 4
    at = start + row * (int(y) if height < 0 else height - 1 - int(y)) + int(x) * bits // 8
    blue, green, red = raw[at:at + 3]
    return red, green, blue


class Stop(Exception):
    """Going on makes no sense, or could touch something that is not ours."""


def build(folder: pathlib.Path) -> None:
    program = folder / "TestWindow"
    subprocess.run(["swiftc", "-swift-version", "5", str(HERE / "TestWindow.swift"), "-o", str(program)], check=True)
    for name, bundle_id in (FIRST, COVER):
        contents = folder / f"{name}.app" / "Contents"
        (contents / "MacOS").mkdir(parents=True, exist_ok=True)
        (contents / "MacOS" / "TestWindow").write_bytes(program.read_bytes())
        (contents / "MacOS" / "TestWindow").chmod(0o755)
        info = {"CFBundleName": name, "CFBundleIdentifier": bundle_id, "CFBundleExecutable": "TestWindow",
                "CFBundlePackageType": "APPL", "NSHighResolutionCapable": True}
        (contents / "Info.plist").write_bytes(plistlib.dumps(info))


class Window:
    def __init__(self, folder: pathlib.Path, app: tuple[str, str], *frame: int):
        self.name, self.bundle_id = app
        self.events: list[dict] = []
        self.replies: queue.Queue = queue.Queue()
        program = folder / f"{self.name}.app" / "Contents" / "MacOS" / "TestWindow"
        self.process = subprocess.Popen([str(program), *map(str, frame)], text=True, bufsize=1,
                                        stdin=subprocess.PIPE, stdout=subprocess.PIPE)
        threading.Thread(target=self._read, daemon=True).start()

    def _read(self) -> None:
        for line in self.process.stdout:
            message = json.loads(line)
            if "reply" in message:
                self.replies.put(message)
            else:
                self.events.append(message)

    def ask(self, question: str) -> dict:
        try:
            self.process.stdin.write(question + "\n")
            # An answer to an earlier question can come late, from a window that was busy with a menu.
            while (reply := self.replies.get(timeout=5))["reply"] != question.split()[0]:
                pass
            return reply
        except (OSError, queue.Empty):
            raise Stop(f"{self.name} does not answer") from None

    def state(self) -> dict:
        return self.ask("state")

    def place(self, part: str) -> tuple[float, float]:
        return tuple(self.state()["places"][part])

    def got(self, event: str, **fields) -> list[dict]:
        return [e for e in list(self.events) if e["event"] == event and all(e.get(k) == v for k, v in fields.items())]

    def close(self) -> None:
        self.process.terminate()
        try:
            self.process.wait(timeout=3)
        except subprocess.TimeoutExpired:
            self.process.kill()
            self.process.wait()


class Pointer(threading.Thread):
    """Watches all the time how far the pointer goes from where it was."""

    def __init__(self):
        super().__init__(daemon=True)
        self.home, self.farthest, self.over = pointer(), 0.0, False
        self.start()

    def run(self) -> None:
        while not self.over:
            now = pointer()
            self.farthest = max(self.farthest, abs(now[0] - self.home[0]), abs(now[1] - self.home[1]))
            time.sleep(0.004)

    def moved(self) -> float:
        """How far it went since the last question."""
        self.farthest, farthest = 0.0, self.farthest
        return farthest


class Check:
    def __init__(self, eye: Eyeline, first: Window, cover: Window):
        self.eye, self.first, self.cover = eye, first, cover
        self.failed = 0
        self.times: dict[str, list[float]] = {"background": [], "mouse": []}
        self.watch = Pointer()

    def say(self, what: str, ok: bool, detail: object = "") -> bool:
        self.failed += not ok
        print(f"{'PASS' if ok else 'FAIL'}  {what}" + (f"\n      {detail}" if detail and not ok else ""), flush=True)
        return ok

    def note(self, what: str) -> None:
        """Something that is good to know, whichever way it went."""
        print(f"NOTE  {what}", flush=True)

    def send(self, actions) -> tuple[list[dict], str, float]:
        """What was done, why it stopped if it did, and how many milliseconds it took."""
        began = time.monotonic()
        try:
            did, error = self.eye.act(actions)["did"], ""
        except EyelineError as e:
            did, error = [], e.reason or str(e)
        return did, error, (time.monotonic() - began) * 1000

    # The first part: nobody notices.

    def disturbed(self) -> str:
        """What the owner would have noticed since the last time, or nothing."""
        noticed = []
        if (far := self.watch.moved()) > 1:
            noticed.append(f"the pointer moved by {far:.0f} points")
        state = self.cover.state()
        if not (state["in_front"] and state["key"]) or self.cover.got("went back"):
            noticed.append("the app in front did not stay there")
        if state["focus"] != "field":
            noticed.append("the owner's cursor left their field")
        strays = [e for e in self.cover.events if e["event"] not in ("came forward", "went back")]
        if strays:
            noticed.append(f"the owner's window received {strays}")
        return "; ".join(noticed)

    def quietly(self, what: str, actions, happened, mode: str = "background") -> bool:
        """Act in the covered window, and see that it happened there and that the owner noticed nothing."""
        for window in (self.first, self.cover):
            window.events.clear()
        self.watch.moved()
        actions = [{"mode": mode, **a} for a in (actions if isinstance(actions, list) else [actions])]
        did, error, took = self.send(actions)
        ok = not error and until(happened)
        noticed = self.disturbed()
        how = "/".join(d["result"] for d in did)
        if ok:
            self.times["background"].append(took / len(actions))
        detail = error or noticed or f"it said {how}, and the window received {self.first.events}, scrolled to {self.first.state()['scrolled']}"
        return self.say(f"{what} ({how or 'nothing'}, {took:.0f} ms)", ok and not noticed, detail)

    def refused(self, what: str, actions, because: str) -> None:
        for window in (self.first, self.cover):
            window.events.clear()
        did, error, _ = self.send(actions)
        time.sleep(0.1)
        self.say(what, because in error and not self.first.events and not self.disturbed(),
                 error or f"it was done: {did} {self.first.events}")

    def bring_forward(self, window: Window) -> None:
        for other in (self.first, self.cover):
            other.ask(f"yield {window.bundle_id}")
        window.ask("activate")
        if not until(lambda: window.state()["in_front"]):
            did, error, _ = self.send({"type": "open_app", "app": window.bundle_id, "front": True})
            if not until(lambda: window.state()["in_front"], 2):
                raise Stop(f"{window.name} does not come to the front ({error or did})")
            window.ask("activate")

    def list(self, **which) -> tuple[dict, float]:
        began = time.monotonic()
        listed = self.eye.elements(**which)
        return listed, (time.monotonic() - began) * 1000

    def in_the_background(self) -> None:
        first, app = self.first, self.first.bundle_id
        self.bring_forward(self.cover)
        x, y = first.place("button")
        if not self.cover.ask(f"at {x} {y}")["mine"]:
            raise Stop("the one window does not cover the other")

        try:
            listed = [self.list(app=app) for _ in range(5)]
        except EyelineError as e:
            raise Stop(f"the engine cannot look into the covered window: {e.reason or e}") from None
        elements, times = listed[-1][0]["elements"], [took for _, took in listed]
        picture = listed[-1][0]["picture"]
        told = {(e["role"], e["label"]) for e in elements}
        wanted = {("button", "Press me"), ("button", "Not now"), ("field", "First"), ("field", "Second"),
                  ("field", "Password"), ("checkbox", "Tick"), ("row", "Row 2"), ("slider", "")}
        self.say(f"the covered window lists its {len(elements)} controls", wanted <= told, f"missing: {wanted - told}, of {told}")
        self.say(f"the list is there in {statistics.median(times):.0f} ms (the first in {times[0]:.0f} ms, at most 60)",
                 statistics.median(times) <= 60)
        known = {(e["role"], e["label"]): e for e in elements}
        same = {e["id"] for e in elements} == {e["id"] for e in listed[0][0]["elements"]}
        self.say("each control keeps its number", same)

        def by_place(part: str, **more) -> dict:
            """The way of an AI that looks at a picture of that window."""
            (x, y), frame = first.place(part), known_frame
            return {"type": "click", "x": x - frame[0], "y": y - frame[1], "app": app, **picture, **more}

        button = known.get(("button", "Press me"))
        if not button:
            raise Stop("without the list nothing below can work")
        x, y = first.place("button")
        known_frame = (x - button["x"], y - button["y"])
        pressed = lambda: len(first.got("button")) == 1  # noqa: E731
        self.quietly("a covered button is pressed by its number", {"type": "click", "element": button["id"]}, pressed)
        self.quietly("a covered button is pressed by its place", by_place("button"), pressed)
        self.quietly("a covered button is pressed by its name", {"type": "click", "name": "press me", "app": app}, pressed)
        told = self.eye.hand()
        self.say("Eyeline's own hand was where it pressed", near((told["x"], told["y"]), first.place("button"), 2)
                 and told["by"] == "background", told)
        self.pictured(known_frame, picture, app, pressed)
        self.quietly("a box is ticked", by_place("tick"), lambda: first.got("tick", on=True))
        self.quietly("a row of a list is chosen", by_place("row"), lambda: first.got("row", row=2))
        self.refused("a greyed out button is refused", {**by_place("greyed"), "mode": "background"}, "greyed out")

        text = "types caf\u00e9 \U0001f600 here"
        typed = lambda part, text: lambda: first.state()[part] == text  # noqa: E731
        self.quietly("text goes into a covered field", [by_place("field"), {"type": "type", "text": text}], typed("text", text))
        self.quietly("Select All goes by the menu, and new text replaces the old",
                     [{"type": "key", "key": "a", "modifiers": ["cmd"], "app": app}, {"type": "type", "text": "new", "app": app}],
                     typed("text", "new"))
        self.quietly("Return in a field does what Return does", {"type": "type", "text": "!\n", "app": app},
                     lambda: first.got("entered", text="new!"))
        first.ask("clear")
        self.quietly("a tab leads on to the next field", [by_place("field"), {"type": "type", "text": "one\ttwo", "app": app}],
                     lambda: (s := first.state())["text"] == "one" and s["second"] == "two")
        self.quietly("a single key reaches the covered field", {"type": "key", "key": "x", "app": app}, typed("second", "twox"))
        password = known[("field", "Password")]
        self.refused("typing into a password field is refused",
                     {"type": "type", "text": "x", "element": password["id"], "mode": "background"}, "password field")

        self.quietly("a shortcut goes by the menu item that has it", {"type": "key", "key": "n", "modifiers": ["cmd"], "app": app},
                     lambda: first.got("new"))
        for what, steps in (("down", 3), ("up again", -2)):
            self.quietly(f"a covered area scrolls {what} by 40 points a step", {**by_place("area"), "type": "scroll", "dy": steps},
                         self.scrolls(steps))
        self.quietly("without a place, the largest area that can scroll does", {"type": "scroll", "dy": 2, "app": app}, self.scrolls(2))
        slider = first.place("slider")
        x, y = slider[0] - known_frame[0], slider[1] - known_frame[1]
        self.quietly("a slider is dragged", {"type": "drag", "from": [x - 90, y], "to": [x, y], "app": app, **picture},
                     lambda: 35 < first.state()["slider"] < 65)

        came = lambda: [(e["what"], near(e["at"], first.place("canvas"))) for e in first.got("canvas")]  # noqa: E731
        self.quietly("a right click reaches a view that draws itself", by_place("canvas", button="right"),
                     lambda: came() == [("right down", True), ("right up", True)])

        self.beside_the_owner(by_place, app)
        self.menu("a choice", by_place("choice", mode="background"), "Blue", "choice")
        time.sleep(0.8)  # a right click waits until nobody has used the mouse for 0.7 s
        self.menu("the menu of a right click", by_place("row", button="right", mode="background"), "Rename", "rename")
        times = self.times["background"]
        if times:
            self.note(f"one action in the background takes {statistics.median(times):.0f} ms in the middle, {max(times):.0f} at most")

    def scrolls(self, steps: int):
        """Whether the area moves by this much from where it is now, and stays there."""
        def rests() -> float:
            now = self.first.state()["scrolled"]
            while time.sleep(0.12) or (then := now) != (now := self.first.state()["scrolled"]):
                pass
            return now
        began = rests()
        return lambda: abs(rests() - began - 40 * steps) < 2

    def pictured(self, corner, picture: dict, app: str, pressed) -> None:
        """The covered window has a picture of its own, and a place in it is that place in the window."""
        first = self.first
        began = time.monotonic()
        try:
            seen = self.eye.frame(app=app)
        except EyelineError as e:
            self.say("the covered window has a picture of its own", False, e.reason or e)
            return
        took = (time.monotonic() - began) * 1000
        x, y = (a - b for a, b in zip(first.place("canvas"), corner))
        colour = colour_at(seen.jpeg, x * seen.width / picture["w"], y * seen.height / picture["h"])
        right = (seen.width, seen.height, seen.window) == (picture["w"], picture["h"], picture["window"])
        self.say(f"the covered window has a picture of its own ({took:.0f} ms)",
                 right and max(abs(a - b) for a, b in zip(colour, (26, 128, 128))) < 40, f"{seen.width}x{seen.height}, colour {colour}")
        half = self.eye.frame(app=app, max_w=300, max_h=300)
        x, y = ((a - b) * half.width / seen.width for a, b in zip(first.place("button"), corner))
        action = {"type": "click", "x": x, "y": y, "app": app, "window": half.window, "w": half.width, "h": half.height}
        self.quietly("a place in a smaller picture of it can be pressed", action, pressed)

    def beside_the_owner(self, by_place, app: str) -> None:
        """The owner types in one window of an app while an AI works in another window of it."""
        first = self.first
        # The engine keeps an app that it used behind the owner's for 0.6 s, unless the owner pressed something.
        time.sleep(0.8)
        self.cover.ask(f"yield {first.bundle_id}")
        first.ask("twin")
        if not until(lambda: first.state()["twin_key"] and first.state()["in_front"]):
            self.say("the check with two windows of one app", False, "its second window did not come to the front")
        else:
            first.events.clear()
            _, error, _ = self.send(by_place("button", mode="background"))
            done = until(lambda: first.got("button"))
            state = first.state()
            kept = state["twin_key"] and state["twin_focus"] == "twin"
            self.say("beside the owner in the same app, a button is pressed and their cursor stays", done and kept,
                     error or f"pressed: {done}, cursor: {state['twin_focus'] or 'elsewhere'}")
            _, error, _ = self.send([by_place("field", mode="background")])
            self.say("beside the owner in the same app, no field takes their keyboard", "another window" in error, error)
            if state["trusted"]:
                x, y = first.place("second")
                answer = self.cover.ask(f"focus {state['pid']} {x} {y}")
                time.sleep(0.1)
                state = first.state()
                moved = not (state["twin_key"] and state["twin_focus"] == "twin")
                self.note("giving a field of another window the keyboard "
                          + ("takes it from the owner's window" if moved else "leaves the owner's window alone")
                          + f" (answers {answer['hit']} and {answer['set']})")
        first.ask("untwin")
        self.bring_forward(self.cover)
        self.watch.moved()

    def menu(self, what: str, opener: dict, item: str, event: str) -> None:
        """Open a menu in the covered window and choose from it. It lies on top of everything for that moment."""
        first = self.first
        for window in (first, self.cover):
            window.events.clear()
        self.watch.moved()
        _, error, took = self.send(opener)
        items = {}
        if not error:
            until(lambda: items.update({e["label"]: e for e in self.eye.elements(app=first.bundle_id)["elements"]
                                        if e["role"] == "menuitem"}) or item in items, 1)
        if item in items:
            _, error, more = self.send({"type": "click", "element": items[item]["id"], "mode": "background"})
            chosen = until(lambda: first.got(event))
            noticed = self.disturbed()
            self.say(f"{what} is opened and chosen from in the background ({took:.0f} and {more:.0f} ms)",
                     chosen and not noticed, error or noticed or first.events)
        else:
            hangs = {}
            with contextlib.suppress(Stop):
                hangs = {where: roles for where, roles in first.ask("menus").items() if where != "reply"}
            self.say(f"{what} is opened and chosen from in the background", False,
                     error or f"it lists only these items: {list(items)}, and the app says {hangs}")
            self.send({"type": "key", "key": "escape", "app": first.bundle_id, "mode": "background"})

    # The second part: with the real mouse and keyboard.

    def guard(self, *points) -> None:
        for x, y in points:
            if not any(w.ask(f"at {x} {y}")["mine"] for w in (self.first, self.cover)):
                raise Stop("something else covers the test windows")
        if not any(w.state()["in_front"] for w in (self.first, self.cover)):
            self.bring_forward(self.cover)
        if not any(w.state()["in_front"] for w in (self.first, self.cover)):
            raise Stop("another app is in front, so keys could reach it")

    def with_the_mouse(self, what: str, actions, happened, points=()) -> bool:
        """Act with the real mouse or keyboard, and see that the pointer and the app in front are put back."""
        self.guard(*points)
        home = pointer()
        for window in (self.first, self.cover):
            window.events.clear()
        actions = [{"mode": "mouse", **a} for a in (actions if isinstance(actions, list) else [actions])]
        did, error, took = self.send(actions)
        done = not error and until(happened)
        back = until(lambda: self.cover.state()["in_front"], 0.5)
        noticed = []
        if not near(pointer(), home):
            noticed.append(f"the pointer is at {pointer()} and was at {home}")
        if not back:
            noticed.append(f"the owner's app is not in front again, but {self.cover.state()['front'] or 'nothing'}")
        strays = [e for e in self.cover.events if e["event"] not in ("came forward", "went back")]
        if strays:
            noticed.append(f"the owner's window received {strays}")
        if done and len(actions) == 1:
            self.times["mouse"].append(took)
        return self.say(f"{what} ({took:.0f} ms)", done and not noticed, error or "; ".join(noticed)
                        or f"the window received {self.first.events}, scrolled to {self.first.state()['scrolled']}")

    def halt(self, **which) -> None:
        self.eye._send(urllib.request.Request(self.eye.url + "/halt", json.dumps(which).encode(), {"Content-Type": "application/json"}), 5)

    def stops_at_once(self, what: str, actions, count, whole: int, points=()) -> None:
        """The user says stop in the middle of it. `count`: how much of it has arrived."""
        self.guard(*points)
        for window in (self.first, self.cover):
            window.events.clear()
        answers: queue.Queue = queue.Queue()
        threading.Thread(target=lambda: answers.put(self.send(actions)), daemon=True).start()
        began = until(lambda: count() > 0, 3)
        time.sleep(0.1)
        at = time.monotonic()
        self.halt()
        last, seen = at, count()
        # The window tells what has arrived, and that takes a moment too.
        while time.monotonic() < at + 0.7:
            if (now := count()) != seen:
                last, seen = time.monotonic(), now
        try:
            error = answers.get(timeout=5)[1]
        except queue.Empty:
            error = "no answer"
        late = (last - at) * 1000
        self.say(f"\"stop\" ends {what}: {seen} of {whole} had arrived, the last {late:.0f} ms after it",
                 began and seen < whole and late < 150 and "said stop" in error, error or "it went on to the end")
        self.halt(off=True)
        self.bring_forward(self.cover)

    def with_the_real_mouse(self) -> None:
        first, app = self.first, self.first.bundle_id
        self.bring_forward(self.cover)
        frame = self.eye.frame(max_w=320)
        if frame is None:
            raise Stop("the engine has no picture; may it record the screen?")
        left, top, width, height = frame.screen
        on = {"app": app, "seq": frame.seq, "w": width, "h": height}

        def at(part: str, **more) -> dict:
            x, y = first.place(part)
            return {"type": "click", "x": x - left, "y": y - top, **on, **more}

        button, canvas, area = (first.place(part) for part in ("button", "canvas", "area"))
        self.with_the_mouse("the real mouse clicks a covered button", at("button"), lambda: len(first.got("button")) == 1, [button])
        self.with_the_mouse("a double click counts 1 and 2", at("canvas", count=2),
                            lambda: [e["clicks"] for e in first.got("canvas", what="down")] == [1, 2]
                            and [e["number"] for e in first.got("canvas", what="down")]
                            == [e["number"] for e in first.got("canvas", what="up")], [canvas])
        x, y = canvas[0] - left, canvas[1] - top
        self.with_the_mouse("a drag arrives whole", {"type": "drag", "from": [x - 60, y - 40], "to": [x + 60, y + 40], **on},
                            lambda: all(first.got("canvas", what=kind) for kind in ("down", "drag", "up"))
                            and len({e["number"] for e in first.got("canvas")}) == 1, [canvas])
        self.with_the_mouse("the wheel scrolls by 40 points a step", {**at("area"), "type": "scroll", "dy": 5}, self.scrolls(5), [area])
        self.with_the_mouse("and does so without a place", {"type": "scroll", "dy": -2, "app": app}, self.scrolls(-2), [area])
        self.with_the_mouse("a click holds Command and Shift", at("canvas", modifiers=["meta", "shift"]),
                            lambda: [e["modifiers"] for e in first.got("canvas", what="down")] == [["shift", "meta"]], [canvas])
        self.with_the_mouse("and they are released afterwards", at("canvas"),
                            lambda: [e["modifiers"] for e in first.got("canvas", what="down")] == [[]], [canvas])
        first.ask("clear")
        text = "eyeline types more than twenty characters, caf\u00e9 included"
        self.with_the_mouse("a click and then text", [at("field"), {"type": "type", "text": text, "app": app}],
                            lambda: first.state()["text"] == text, [first.place("field")])
        self.with_the_mouse("a shortcut from the keyboard", {"type": "key", "key": "n", "modifiers": ["meta"], "app": app},
                            lambda: first.got("new"))
        first.ask("clear")
        long = "this goes on and on " * 150
        self.stops_at_once("a long text", [at("field", mode="mouse"), {"type": "type", "text": long, "app": app, "mode": "mouse"}],
                           lambda: len(first.state()["text"]), len(long), [first.place("field")])
        self.stops_at_once("a list of clicks", [at("canvas", mode="mouse") for _ in range(40)],
                           lambda: len(first.got("canvas", what="down")), 40, [canvas])
        first.ask("clear")
        self.with_the_mouse("and what comes after it is done again", [at("field"), {"type": "type", "text": "hello", "app": app}],
                            lambda: first.state()["text"] == "hello", [first.place("field")])
        for kind, what, expected, action in ((BUTTONS, "a click", 1, at("canvas")),
                                             (KEYS, "a key", 1, {"type": "key", "key": "x", "app": app}),
                                             (KEYS, "typed text", 0, {"type": "type", "text": "y", "app": app})):
            time.sleep(COUNTED)
            before = presses()[kind]
            self.guard()
            _, error, _ = self.send({"mode": "mouse", **action})
            time.sleep(COUNTED)
            counted = presses()[kind] - before
            self.say(f"macOS counts {what} by the engine as {expected} presses", counted == expected, error or counted)
        times = self.times["mouse"]
        if times:
            self.note(f"one action with the real mouse takes {statistics.median(times):.0f} ms in the middle, {max(times):.0f} at most")


class Page(ThreadingHTTPServer):
    """Serves page.html and collects what happens in it."""
    daemon_threads = True

    def __init__(self):
        super().__init__(("127.0.0.1", 0), PageHandler)
        self.events: list[dict] = []
        threading.Thread(target=self.serve_forever, kwargs={"poll_interval": 0.05}, daemon=True).start()

    def address(self, page: str) -> str:
        return f"http://127.0.0.1:{self.server_port}/?page={page}"

    def got(self, event: str, **fields) -> list[dict]:
        return [e for e in list(self.events) if e["event"] == event and all(e.get(k) == v for k, v in fields.items())]


class PageHandler(BaseHTTPRequestHandler):
    def log_message(self, *_): pass

    def do_GET(self):
        body = (HERE / "page.html").read_bytes() if self.path.startswith("/?page=") else b""
        self.send_response(200 if body else 404)
        self.send_header("Content-Type", "text/html; charset=utf-8")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def do_POST(self):
        self.server.events.append(json.loads(self.rfile.read(int(self.headers["Content-Length"]))))
        self.send_response(204)
        self.end_headers()


def cost_of(app: str) -> tuple[float, float]:
    """Processor seconds so far, and megabytes in use, of an app with all its helpers."""
    listed = subprocess.run(["ps", "-Axo", "time=,rss=,comm="], capture_output=True, text=True, check=True).stdout
    seconds = megabytes = 0.0
    for line in listed.splitlines():
        time_used, size, program = line.split(None, 2)
        if f"/{app}.app/" in program:
            *hours, minutes, rest = time_used.split(":")
            seconds += int(hours[0] if hours else 0) * 3600 + int(minutes) * 60 + float(rest)
            megabytes += int(size) / 1024
    return seconds, megabytes


class Browsing(Check):
    """The third part: our own page in a browser that is open, covered by a window of ours."""

    def __init__(self, eye: Eyeline, cover: Window, page: Page, app: str):
        super().__init__(eye, cover, cover)
        self.page, self.app = page, app

    def quietly(self, what: str, actions, happened, mode: str = "background") -> bool:
        self.cover.events.clear()
        self.page.events.clear()
        self.watch.moved()
        actions = [{"mode": mode, "app": self.app, **a} for a in (actions if isinstance(actions, list) else [actions])]
        did, error, took = self.send(actions)
        ok, noticed = not error and until(happened), self.disturbed()
        how = "/".join(d["result"] for d in did)
        return self.say(f"{what} ({how or 'nothing'}, {took:.0f} ms)", ok and not noticed,
                        error or noticed or f"the page received {self.page.events}")

    def cost(self, what: str, seconds: float = 4) -> None:
        before, _ = cost_of(self.app)
        time.sleep(seconds)
        after, megabytes = cost_of(self.app)
        self.note(f"{what}, {self.app} uses {(after - before) / seconds * 100:.1f}% of one core and {megabytes:.0f} MB")

    def run(self, loaded: dict) -> None:
        page, app = self.page, self.app
        self.bring_forward(self.cover)
        self.cost("before anybody asked for its pages")
        tabs, took = self.list(app=app, only="tabs")
        ours = [e for e in tabs["elements"] if e["label"].startswith("Eyeline Test")]
        self.say(f"its {len(tabs['elements'])} tabs are listed ({took:.0f} ms), our two among them", len(ours) == 2,
                 [e["label"][:12] for e in tabs["elements"]])
        listed, first = self.list(app=app)
        _, again = self.list(app=app)
        self.note(f"the first list of the page takes {first:.0f} ms, the next one {again:.0f} ms, {len(listed['elements'])} controls")
        known = {e["label"]: e for e in listed["elements"]}
        button, picture = known.get("Press the page"), listed["picture"]
        if not self.say("the page behind another window tells what it holds", bool(button), sorted(known)[:20]):
            return
        self.quietly("a button of the page is pressed", {"type": "click", "element": button["id"]}, lambda: page.got("button"))
        # The canvas says nothing about itself, so its place comes from that of the button.
        scale = button["w"] / loaded["button"][2]
        x, y = (button[side] + (loaded["canvas"][i] - loaded["button"][i]) * scale for i, side in enumerate("xy"))
        for button_, number in (("left", 0), ("right", 2)):
            self.quietly(f"a {button_} click arrives in a canvas of the page, at the right place",
                         {"type": "click", "x": x, "y": y, "button": button_, **picture},
                         lambda: near([page.got("canvas", button=number)[0][side] for side in "xy"], (130, 45), 3)
                         if page.got("canvas", button=number) else False)
        for label, part in (("One line", "input"), ("Many lines", "textarea"), ("Editor", "#editor")):
            if label in known:
                self.quietly(f"text goes into the page ({label})",
                             {"type": "type", "text": "caf\u00e9 Q7", "element": known[label]["id"]},
                             lambda: any(e["text"].strip() == "caf\u00e9 Q7" for e in page.got("text", part=part)))
            else:
                self.say(f"text goes into the page ({label})", False, "it is not in the list")
        self.quietly("Return reaches the editor of the page", {"type": "key", "key": "enter"}, lambda: page.got("key", key="Enter"))
        self.quietly("the page scrolls", {"type": "scroll", "x": x, "y": y, "dy": 3, **picture}, lambda: page.got("scroll"))
        self.quietly("another tab is shown by its name", {"type": "click", "name": "Eyeline Test one", "role": "tab"},
                     lambda: page.got("visible", page="one"))
        self.quietly("and back again", {"type": "click", "name": "Eyeline Test two", "role": "tab"}, lambda: page.got("visible", page="two"))
        self.cost("while it tells what its pages hold")

    def close(self) -> None:
        """Close our two tabs, each only while it is the one that the browser shows."""
        for _ in range(2):
            with contextlib.suppress(EyelineError):
                if not self.eye.elements(app=self.app, only="tabs")["window"].startswith("Eyeline Test"):
                    break
                self.page.events.clear()
                self.send({"type": "key", "key": "w", "modifiers": ["meta"], "app": self.app, "mode": "background"})
                if not until(lambda: self.page.got("closed"), 2):
                    break
        else:
            return
        self.note("please close the tabs called Eyeline Test yourself")


def in_the_browser(eye: Eyeline, folder: pathlib.Path, app: str) -> int:
    page = Page()
    for which in ("one", "two"):
        subprocess.run(["open", "-g", "-a", app, page.address(which)], check=True)
        if not until(lambda: page.got("loaded", page=which), 10):
            raise Stop(f"{app} does not show the test page")
    loaded = page.got("loaded", page="two")[0]
    x, y, width, height = eye.frame(app=app).screen
    cover = Window(folder, COVER, x, y, width, height)
    try:
        cover.state()
        browsing = Browsing(eye, cover, page, app)
        try:
            browsing.run(loaded)
        finally:
            browsing.close()
        return browsing.failed
    finally:
        cover.close()
        page.shutdown()


@contextlib.contextmanager
def own_engine(program: pathlib.Path):
    """An engine for these checks alone. It shares nothing with one that the owner runs."""
    with socket.socket() as free:
        free.bind(("127.0.0.1", 0))
        port = free.getsockname()[1]
    token = os.urandom(16).hex()
    options = ["--background", "--port", str(port), "--token", token, "--allow-input"]
    with tempfile.TemporaryDirectory() as home:
        log = pathlib.Path(home) / "log"
        log.touch()
        engine = None
        if program.suffix == ".app":
            # Started by macOS, it has the permissions of that app and not those of this terminal.
            subprocess.run(["open", "-n", "-g", "--env", f"HOME={home}", "--env", "EYELINE_TRACE=1", "--stdout", str(log), "--stderr", str(log),
                            str(program.resolve()), "--args", *options], check=True)
        else:
            with log.open("w") as out:
                engine = subprocess.Popen([str(program.resolve()), *options], env={**os.environ, "HOME": home, "EYELINE_TRACE": "1"},
                                          stdout=out, stderr=out)
        eye = Eyeline(f"http://127.0.0.1:{port}", token)
        try:
            if not until(lambda: answers(eye) or (engine and engine.poll() is not None), 10) or not answers(eye):
                raise Stop(f"the engine did not start: {log.read_text().strip() or 'it says nothing'}")
            yield eye
        finally:
            with contextlib.suppress(OSError):
                key = (pathlib.Path(home) / ".eyeline" / f"control-{port}").read_text().strip()
                quit_it = urllib.request.Request(f"{eye.url}/control/do", b'{"do":"quit"}', {"Authorization": f"Bearer {key}"})
                urllib.request.urlopen(quit_it, timeout=5).close()
            if engine:
                try:
                    engine.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    engine.kill()
            else:
                until(lambda: not answers(eye), 5)
            if said := log.read_text().strip():
                print("What the engine noted:")
                print("\n".join(f"      {line}" for line in said.splitlines()))


def answers(eye: Eyeline) -> bool:
    try:
        return bool(eye.health())
    except EyelineError:
        return False


def run(eye: Eyeline, only: str | None, browser: str | None) -> int:
    state = eye.stats()["input"]
    if state == "disabled":
        raise Stop("start the engine with --allow-input first")
    windows: list[Window] = []
    with tempfile.TemporaryDirectory() as folder:
        build(pathlib.Path(folder))
        try:
            windows.append(Window(pathlib.Path(folder), FIRST, 200, 150, 600, 560))
            windows.append(Window(pathlib.Path(folder), COVER, 180, 130, 660, 620))
            states = [window.state() for window in windows]
            if states[0]["locked"]:
                raise Stop("the screen is locked, so no window can come to the front")
            check = Check(eye, *windows)
            began = time.monotonic()
            if only != "mouse":
                check.in_the_background()
            if only != "background":
                check.with_the_real_mouse()
            if browser:
                while windows:
                    windows.pop().close()
                check.failed += in_the_browser(eye, pathlib.Path(folder), browser)
            print(f"{'All checks passed' if not check.failed else f'{check.failed} checks failed'}, "
                  f"in {time.monotonic() - began:.0f} seconds.")
            return 1 if check.failed else 0
        finally:
            for window in windows:
                window.close()


def main() -> int:
    options = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    options.add_argument("--engine", type=pathlib.Path, metavar="PROGRAM", help="start this engine for the checks")
    options.add_argument("--url", default="http://127.0.0.1:7878")
    options.add_argument("--only", choices=("background", "mouse"), help="only one of the two parts")
    options.add_argument("--browser", metavar="NAME", help="also use two tabs with a test page in this open browser")
    options.add_argument("--build", type=pathlib.Path, metavar="DIR")
    chosen = options.parse_args()
    if chosen.build:
        chosen.build.mkdir(parents=True, exist_ok=True)
        build(chosen.build)
        return 0
    try:
        with own_engine(chosen.engine) if chosen.engine else contextlib.nullcontext(Eyeline(chosen.url)) as eye:
            return run(eye, chosen.only, chosen.browser)
    except Stop as e:
        print(f"STOPPED  {e}. Nothing more was clicked or typed.")
        return 2


if __name__ == "__main__":
    sys.exit(main())
