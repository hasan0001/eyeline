#!/usr/bin/env python3
"""Tries the real engine in a Wayland session, as far as such a session lets a program look and act.

It opens a text editor of its own and types there. The desktop has to share its screen without asking, as the portal for
wlroots does with chooser_type=none; see the comments in the test for what is expected.

    python3 tests/wayland.py path/to/eyeline
"""

import json
import os
import shutil
import subprocess
import sys
import tempfile
import time
import urllib.error
import urllib.parse
import urllib.request


class Failed(Exception):
    pass


class Stage:
    TOKEN, PORT = "a-token-for-this-try-only", 47922

    def __init__(self, engine):
        self.dir = tempfile.mkdtemp(prefix="sample-")
        self.program = engine
        self.env = dict(os.environ, HOME=self.dir, EYELINE_TRACE="1")
        self.env.pop("DISPLAY", None)
        self.trace = open(os.path.join(self.dir, "trace"), "w", encoding="utf-8")
        self.engine = None
        self.paper = os.path.join(self.dir, "paper.txt")
        with open(self.paper, "w", encoding="utf-8") as file:
            file.write("one\n")
        self.editor = subprocess.Popen(["mousepad", self.paper], env=self.env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        self.start()
        time.sleep(2)

    def start(self):
        words = [self.program, "--background", "--allow-input", "--token", self.TOKEN, "--port", str(self.PORT)]
        self.engine = subprocess.Popen(words, env=self.env, stdout=self.trace, stderr=self.trace)
        end = time.monotonic() + 5
        while time.monotonic() < end:
            try:
                if self.ask("/health")[0] == 200:
                    return
            except OSError:
                time.sleep(0.05)
        raise Failed("the engine did not start")

    def stop(self):
        self.engine.terminate()
        self.engine.wait(5)

    def end(self):
        self.stop()
        self.editor.kill()
        self.editor.wait(5)
        self.trace.close()
        with open(os.path.join(self.dir, "trace"), encoding="utf-8") as file:
            said = file.read().splitlines()
        shutil.rmtree(self.dir)
        return said

    def ask(self, path, body=None):
        data = None if body is None else json.dumps(body).encode()
        request = urllib.request.Request(f"http://127.0.0.1:{self.PORT}{path}", data, {"Authorization": "Bearer " + self.TOKEN})
        try:
            with urllib.request.urlopen(request, timeout=40) as answer:
                return answer.status, answer.headers, answer.read()
        except urllib.error.HTTPError as answer:
            return answer.code, answer.headers, answer.read()

    def elements(self, app="Org.xfce.mousepad"):
        status, _, body = self.ask("/elements?app=" + urllib.parse.quote(app))
        told = json.loads(body)
        if status != 200:
            raise Failed(f"{status} {told['error']}")
        return told["elements"]

    def act(self, **action):
        began = time.monotonic()
        status, _, body = self.ask("/act", [action])
        if status != 200:
            raise Failed(f"{status} {json.loads(body)['error']}")
        return f"{(time.monotonic() - began) * 1000:.0f} ms"

    def refused(self, because, **action):
        try:
            self.act(**action)
        except Failed as why:
            if because in str(why):
                return str(why)
            raise Failed(f"refused for another reason: {why}") from None
        raise Failed("it was not refused")

    def picture(self):
        began = time.monotonic()
        status, heads, body = self.ask("/frame")
        if status != 200:
            raise Failed(f"{status} {heads.get('X-Reason')} {body[:200]}")
        return f"{len(body)} bytes, {heads['X-Width']}x{heads['X-Height']}, {(time.monotonic() - began) * 1000:.0f} ms", body, int(heads["X-Seq"])


def sees(s):
    first, body, _ = s.picture()
    second, _, seq = s.picture()
    if keep := os.environ.get("KEEP"):
        with open(keep, "wb") as file:
            file.write(body)
    status, heads, _ = s.ask(f"/frame?after={seq}&wait_ms=1500")
    return f"{first}; then {second}; a still screen gives {status}, {heads.get('X-Reason')}"


def sees_a_change(s):
    _, _, seq = s.picture()
    s.act(type="type", text="A change! ", element=field(s)["id"], app="Mousepad")
    began = time.monotonic()
    status, heads, _ = s.ask(f"/frame?after={seq}&wait_ms=4000&fps=10")
    if status != 200:
        raise Failed(f"{status} {heads.get('X-Reason')}")
    return f"after {(time.monotonic() - began) * 1000:.0f} ms, {float(heads['X-Change']):.4f} of the screen"


def remembers(s):
    """The permission is kept for the next start, readable by its owner only."""
    path = os.path.join(s.dir, ".eyeline", "screen-permission")
    if not os.path.exists(path):
        raise Failed("no permission was kept")
    mode = os.stat(path).st_mode & 0o777
    if mode != 0o600:
        raise Failed(f"others can read it: {mode:o}")
    with open(path, encoding="utf-8") as file:
        before = file.read()
    s.stop()
    s.start()
    again, _, _ = s.picture()
    with open(path, encoding="utf-8") as file:
        return f"after a new start: {again}; the next permission is {'another' if file.read() != before else 'the same'} one"


def field(s):
    return next(e for e in s.elements() if e["role"] == "field")


def lists(s):
    kinds = {}
    began = time.monotonic()
    for one in s.elements("Mousepad"):
        kinds[one["role"]] = kinds.get(one["role"], 0) + 1
    if not kinds.get("menu") or not kinds.get("field"):
        raise Failed(str(kinds))
    return f"{(time.monotonic() - began) * 1000:.0f} ms, {kinds}"


def named(s, role, label):
    for one in s.elements():
        if (one["role"], one["label"]) == (role, label):
            return one["id"]
    raise Failed(f"no {role} {label!r} among {[(e['role'], e['label']) for e in s.elements()[:40]]}")


def writes_and_saves(s):
    text = "Caf\u00e9 \u20ac \U0001F600 "
    took = s.act(type="type", text=text, element=field(s)["id"], app="Mousepad")
    if text not in (field(s).get("value") or ""):
        raise Failed(f"the field holds {field(s).get('value')!r}")
    opened = s.act(type="click", element=named(s, "menu", "File"), app="Mousepad")
    time.sleep(0.3)
    saved = s.act(type="click", element=named(s, "menuitem", "Save"), app="Mousepad")
    end = time.monotonic() + 2
    while time.monotonic() < end:
        with open(s.paper, encoding="utf-8") as file:
            if text in file.read():
                return f"typed in {took}, menu opened in {opened}, saved in {saved}"
        time.sleep(0.05)
    raise Failed("the file was not saved")


def refuses_real_keys(s):
    """A shortcut that the app tells nobody of needs the real keyboard."""
    return s.refused("Wayland", type="key", key="s", modifiers=["ctrl"], app="Mousepad")


def refuses_clicks(s):
    """Nobody tells there which window lies at a place, or where on the screen a window is."""
    before = s.elements()
    edit = next(e for e in before if e["label"] == "Edit")
    said = [s.refused("Wayland", type="click", x=edit["x"], y=edit["y"])]
    said.append(s.refused("Wayland", type="click", x=edit["x"], y=edit["y"], app="Mousepad"))
    said.append(s.refused("Wayland", type="click", x=edit["x"], y=edit["y"], app="Mousepad", mode="background"))
    if len(s.elements()) != len(before):
        raise Failed("a click opened something")
    status, heads, body = s.ask("/frame?app=Mousepad")
    if status == 200:
        raise Failed("there is a picture of a single window")
    return "; ".join(said) + f"; a picture of one window: {status} {heads.get('X-Reason') or body[:200]}"


def costs(s):
    time.sleep(14)
    names = {}
    for task in os.listdir(f"/proc/{s.engine.pid}/task"):
        with open(f"/proc/{s.engine.pid}/task/{task}/comm", encoding="ascii") as file:
            name = file.read().strip()
            names[name] = names.get(name, 0) + 1

    def used():
        total = 0
        for task in os.listdir(f"/proc/{s.engine.pid}/task"):
            with open(f"/proc/{s.engine.pid}/task/{task}/schedstat", encoding="ascii") as file:
                total += int(file.read().split()[0])
        return total

    before = used()
    time.sleep(8)
    share = (used() - before) / 8 / 1e7
    if share > 0.2:
        raise Failed(f"{share:.3f} % of a core while nobody looks, {names}")
    return f"{share:.3f} % of a core while nobody looks; threads {names}"


def main(words):
    s = Stage(os.path.abspath(words[0]))
    failed = 0
    for what, check in [("sees the screen", sees), ("sees a change", sees_a_change), ("lists what can be used", lists),
                        ("types and saves in the background", writes_and_saves), ("refuses clicks at a place", refuses_clicks), ("refuses real keys", refuses_real_keys),
                        ("remembers the permission", remembers), ("costs", costs)]:
        try:
            print(f"ok      {what}: {check(s)}", flush=True)
        except Failed as why:
            failed += 1
            print(f"FAILED  {what}: {why}", flush=True)
    print("--- what the engine wrote")
    print("\n".join(s.end()[-40:]))
    print(f"--- {failed} failed")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
