#!/usr/bin/env python3
"""Drives the real engine from outside, as an AI does, on a Linux desktop with an X server.

It opens windows of its own and acts only there. Run it on a desktop that nobody uses, because --real takes the mouse:

    export XDG_RUNTIME_DIR=$(mktemp -d)   # else two desktops of one person share the bus of the controls
    dbus-run-session -- bash -c 'Xvfb :7 -screen 0 1280x800x24 & export DISPLAY=:7; sleep 1; openbox & sleep 1;
                                 python3 tests/linux.py path/to/eyeline --real --apps'

It needs python3-gi with Gtk 3, xdotool, and a window manager. Without --real every action is one that may not use the
real mouse or keyboard.
"""

import json
import os
import shutil
import signal
import subprocess
import sys
import tempfile
import threading
import time
import urllib.error
import urllib.parse
import urllib.request

SECRET = "hunter2"


def window(log, title):
    """A window with one of each control. It writes down what happens to them."""
    import gi

    gi.require_version("Gtk", "3.0")
    from gi.repository import GLib, Gdk, Gtk

    GLib.set_prgname(title)
    Gdk.set_program_class(title)

    def tell(line):
        with open(log, "a", encoding="utf-8") as file:
            file.write(json.dumps(line) + "\n")
        with open(log + ".times", "a", encoding="utf-8") as file:
            file.write(f"{time.time()}\n")

    win = Gtk.Window(title=f"{title} to try Eyeline on")
    keys = Gtk.AccelGroup()
    win.add_accel_group(keys)
    grid = Gtk.Grid(column_spacing=8, row_spacing=6, margin=8)
    bar, file, menu = Gtk.MenuBar(), Gtk.MenuItem(label="File"), Gtk.Menu()
    file.set_submenu(menu)
    bar.append(file)
    for name, key, on in [("Save", "s", True), ("Greyed", "g", False)]:
        item = Gtk.MenuItem(label=name, sensitive=on)
        item.add_accelerator("activate", keys, ord(key), Gdk.ModifierType.CONTROL_MASK, Gtk.AccelFlags.VISIBLE)
        item.connect("activate", lambda _, name=name: tell(f"menu {name}"))
        menu.append(item)
    grid.attach(bar, 0, 0, 3, 1)

    def field(row, name, widget, shown):
        label = Gtk.Label(label=name, xalign=0)
        label.set_mnemonic_widget(widget)
        grid.attach(label, 0, row, 1, 1)
        grid.attach(shown, 1, row, 2, 1)

    name = Gtk.Entry(hexpand=True)
    name.connect("changed", lambda w: tell(f"name={w.get_text()}"))
    name.connect("activate", lambda w: tell("name confirmed"))
    field(1, "Name", name, name)
    notes = Gtk.TextView()
    notes.get_buffer().connect("changed", lambda b: tell(f"notes={b.get_text(*b.get_bounds(), False)}"))
    area = Gtk.ScrolledWindow(min_content_height=70)
    area.add(notes)
    field(2, "Notes", notes, area)
    password = Gtk.Entry(visibility=False, text=SECRET)
    password.connect("changed", lambda w: tell("the password was changed"))
    field(3, "Password", password, password)
    press, off, tick = Gtk.Button(label="Press me"), Gtk.Button(label="Not now", sensitive=False), Gtk.CheckButton(label="Tick me")
    press.connect("clicked", lambda _: tell("pressed"))
    tick.connect("toggled", lambda w: tell(f"ticked={w.get_active()}"))
    for i, widget in enumerate([press, off, tick]):
        grid.attach(widget, i, 4, 1, 1)
    colour = Gtk.ComboBoxText()
    for one in ["Red", "Green", "Blue"]:
        colour.append_text(one)
    colour.connect("changed", lambda w: tell(f"colour={w.get_active_text()}"))
    field(5, "Colour", colour, colour)
    size = Gtk.Scale.new_with_range(Gtk.Orientation.HORIZONTAL, 0, 100, 1)
    size.connect("value-changed", lambda w: tell(f"size={w.get_value():.0f}"))
    field(6, "Size", size, size)
    rows = Gtk.ListStore(str)
    for i in range(1, 201):
        rows.append([f"Row {i}"])
    tree = Gtk.TreeView(model=rows, headers_visible=False)
    tree.append_column(Gtk.TreeViewColumn("Rows", Gtk.CellRendererText(), text=0))
    tree.get_selection().connect("changed", lambda s: s.get_selected()[1] and tell(f"chosen={rows[s.get_selected()[1]][0]}"))
    tree.connect("row-activated", lambda t, path, _: tell(f"opened={rows[path][0]}"))
    scroll = Gtk.ScrolledWindow(vexpand=True, min_content_height=150)
    scroll.add(tree)
    scroll.get_vadjustment().connect("value-changed", lambda a: tell(f"top={a.get_value():.0f}"))
    grid.attach(scroll, 0, 7, 3, 1)
    if title == "Other":
        # A field that becomes one for a password while somebody types there.
        hide = Gtk.MenuItem(label="Hide the name")
        hide.connect("activate", lambda _: (name.set_visibility(False), tell("hidden")))
        hide.add_accelerator("activate", keys, ord("h"), Gdk.ModifierType.CONTROL_MASK, Gtk.AccelFlags.VISIBLE)
        menu.append(hide)
    win.add(grid)
    win.connect("focus-in-event", lambda *_: tell("got the keyboard"))
    win.connect("key-press-event", lambda _, e: tell(f"key {Gdk.keyval_name(e.keyval)}"))
    win.connect("destroy", Gtk.main_quit)
    win.move(40, 40)
    win.show_all()
    GLib.idle_add(tell, "open")
    Gtk.main()


def run(*words):
    return subprocess.run(words, capture_output=True, text=True, timeout=10).stdout.strip()


def persons():
    """What must stay as it is while something is done in the background."""
    where = dict(part.split("=") for part in run("xdotool", "getmouselocation", "--shell").split())
    return run("xdotool", "getactivewindow"), (where.get("X"), where.get("Y"))


class Failed(Exception):
    pass


class Stage:
    TOKEN, PORT = "a-token-for-this-try-only", 47921

    def __init__(self, engine):
        self.dir = tempfile.mkdtemp(prefix="sample-")
        self.children = []
        env = dict(os.environ, HOME=self.dir, EYELINE_TRACE="1", GTK_MODULES="", NO_AT_BRIDGE="0")
        self.env = env
        self.trace = open(os.path.join(self.dir, "trace"), "w", encoding="utf-8")
        self.start(["Sample"], env)
        self.start(["eyeline-sample"], env, "eyeline-sample")
        self.start(["Persons"], env)
        self.wait(lambda: all("open" in self.lines(n) for n in ["Sample", "eyeline-sample", "Persons"]), "the windows")
        time.sleep(1)
        run("xdotool", "search", "--name", "^Persons to try", "windowactivate", "--sync")
        words = [engine, "--background", "--allow-input", "--token", self.TOKEN, "--port", str(self.PORT)]
        self.engine = subprocess.Popen(words, env=env, stdout=self.trace, stderr=self.trace)
        self.children.append(self.engine)
        self.wait(lambda: self.ask("/health")[0] == 200, "the engine")

    def start(self, names, env, program=None):
        python = sys.executable
        if program:
            # What belongs to Eyeline is known by the name of its program.
            python = os.path.join(self.dir, program)
            shutil.copy(os.path.realpath(sys.executable), python)
        words = [python, os.path.abspath(__file__), "window", self.log(names[0]), names[0]]
        self.children.append(subprocess.Popen(words, env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL))

    def end(self):
        for child in reversed(self.children):
            child.terminate()
            child.wait(5)
        self.trace.close()
        with open(os.path.join(self.dir, "trace"), encoding="utf-8") as file:
            said = file.read().splitlines()
        shutil.rmtree(self.dir)
        return said

    def log(self, name):
        return os.path.join(self.dir, name + ".log")

    def lines(self, name="Sample"):
        try:
            with open(self.log(name), encoding="utf-8") as file:
                return [json.loads(line) for line in file if line.endswith("\n")]
        except FileNotFoundError:
            return []

    def wait(self, true, what, limit=10):
        end = time.monotonic() + limit
        while time.monotonic() < end:
            try:
                if true():
                    return
            except OSError:
                pass
            time.sleep(0.02)
        raise Failed(f"{what} did not come; the window wrote {self.lines()[-12:]}")

    def comes(self, line):
        self.wait(lambda: line in self.lines(), repr(line), 2)

    def ask(self, path, body=None, port=PORT):
        data = None if body is None else json.dumps(body).encode()
        heads = {"Authorization": "Bearer " + self.TOKEN, "X-Eyeline-Session": "eye-try"}
        request = urllib.request.Request(f"http://127.0.0.1:{port}{path}", data, heads)
        try:
            with urllib.request.urlopen(request, timeout=40) as answer:
                return answer.status, answer.headers, answer.read()
        except urllib.error.HTTPError as answer:
            return answer.code, answer.headers, answer.read()

    def listing(self, app="Sample"):
        status, _, body = self.ask("/elements?app=" + urllib.parse.quote(app))
        told = json.loads(body)
        if status != 200:
            raise Failed(f"{status} {told['error']}")
        return told

    def element(self, role, label):
        every = self.listing()["elements"]
        for one in every:
            if (one["role"], one["label"]) == (role, label):
                return one
        raise Failed(f"no {role} {label!r} among {[(e['role'], e['label']) for e in every[:40]]}")

    def act(self, *actions, quietly=True):
        actions = [dict({"app": "Sample"}, **action) for action in actions]
        if quietly:
            for action in actions:
                action["mode"] = "background"
        before, began = persons(), time.monotonic()
        status, _, body = self.ask("/act", actions)
        took = f"{(time.monotonic() - began) * 1000:.0f} ms"
        told = json.loads(body)
        if status != 200:
            raise Failed(f"{status} {told['error']}")
        if quietly and any(did["by"] != "background" for did in told["did"]):
            raise Failed(f"not in the background: {told['did']}")
        if quietly and persons() != before:
            raise Failed(f"the person noticed: {before} became {persons()}")
        return took

    def refused(self, because, *actions, quietly=True):
        try:
            self.act(*actions, quietly=quietly)
        except Failed as why:
            if because not in str(why).lower():
                raise Failed(f"refused for another reason: {why}") from None
            return str(why)
        raise Failed("it was not refused")

    def load(self, seconds):
        def used():
            with open(f"/proc/{self.engine.pid}/schedstat", encoding="ascii"):
                pass
            total = 0
            for task in os.listdir(f"/proc/{self.engine.pid}/task"):
                with open(f"/proc/{self.engine.pid}/task/{task}/schedstat", encoding="ascii") as file:
                    total += int(file.read().split()[0])
            return total

        before = used()
        time.sleep(seconds)
        return f"{(used() - before) / seconds / 1e7:.3f} % of a core"


def click(**more):
    return dict({"type": "click"}, **more)


def types(text, **more):
    return dict({"type": "type", "text": text}, **more)


def key(name, *held, **more):
    return dict({"type": "key", "key": name, "modifiers": list(held)}, **more)


def sees(s):
    began = time.monotonic()
    every = s.listing()["elements"]
    took = (time.monotonic() - began) * 1000
    for role, label in [("field", "Name"), ("field", "Notes"), ("button", "Press me"), ("checkbox", "Tick me"), ("menu", "File"), ("slider", "Size"), ("row", "Row 1")]:
        s.element(role, label)
    if s.element("button", "Not now")["enabled"]:
        raise Failed("the greyed out button does not say so")
    kinds = {}
    for one in every:
        kinds[one["role"]] = kinds.get(one["role"], 0) + 1
    return f"{took:.0f} ms, {kinds}"


def untouched(s):
    time.sleep(0.15)
    if "the password was changed" in s.lines():
        raise Failed("THE PASSWORD WAS TOUCHED")
    return "right"


def keeps_the_password(s):
    if SECRET.encode() in s.ask("/elements?app=Sample")[2]:
        raise Failed("the password was told")
    told, field = s.listing(), s.element("field", "Password")
    there = click(x=field["x"], y=field["y"], w=told["picture"]["w"], h=told["picture"]["h"], window=told["picture"]["window"])
    number = click(element=field["id"])
    said = []
    for what, actions in {
        "typed by its number": [types("x", element=field["id"])],
        "typed by its name": [types("x", name="Password")],
        "chosen by its number, then typed": [number, types("x")],
        "chosen by its place, then typed": [there, types("x")],
        "chosen by its place, then a key": [there, key("a")],
        "chosen by its place, then pasted": [there, key("v", "ctrl")],
    }.items():
        try:
            said.append(f"{what}: {s.refused('', *actions)}")
            untouched(s)
        except Failed as why:
            raise Failed(f"{what}: {why}") from None
    return "; ".join(said)


def presses(s):
    took = s.act(click(name="Press me"))
    s.comes("pressed")
    return took


def ticks(s):
    took = s.act(click(name="Tick me"))
    s.comes("ticked=True")
    if s.element("checkbox", "Tick me").get("value") != "1":
        raise Failed("it does not say so afterwards")
    return took


def writes(s):
    text = "Caf\u00e9 \u20ac \U0001F600"
    field = s.element("field", "Name")["id"]
    took = s.act(types(text, element=field))
    s.comes(f"name={text}")
    s.act(types("!"))
    s.comes(f"name={text}!")
    s.act(click(element=field), types("?"))
    s.comes(f"name={text}!?")
    s.act(key("a", "ctrl"), types("new"))
    s.comes("name=new")
    return took


def writes_lines(s):
    took = s.act(types("one\ntwo", element=s.element("field", "Notes")["id"]))
    s.comes("notes=one\ntwo")
    return took


def chooses(s):
    took = s.act(click(element=s.element("row", "Row 3")["id"]))
    s.comes("chosen=Row 3")
    return took


def opens(s):
    took = s.act(click(element=s.element("row", "Row 4")["id"], count=2))
    s.comes("opened=Row 4")
    return took


def scrolls(s):
    took = s.act({"type": "scroll", "element": s.element("row", "Row 3")["id"], "dy": 3})
    s.wait(lambda: any(line.startswith("top=") for line in s.lines()), "a scroll", 2)
    return f"{took}, {[line for line in s.lines() if line.startswith('top=')][-1]}"


def types_a_choice(s):
    box = next((e for e in s.listing()["elements"] if e["label"] == "Colour"), None)
    if not box or box.get("choices") != ["Red", "Green", "Blue"]:
        raise Failed(f"the box is {box}")
    took = s.act(types("blue", element=box["id"]))
    s.comes("colour=Blue")
    return f"{took}; {s.refused('it offers red, green, blue', types('Pink', element=box['id']))}"


def chooses_from_a_box(s):
    box = next((e for e in s.listing()["elements"] if e["label"] == "Colour"), None)
    if not box:
        raise Failed("it lists no box")
    opened = s.act(click(element=box["id"]))
    time.sleep(0.3)
    every = s.listing()["elements"]
    green = next((e for e in every if e["label"] == "Green"), None)
    if not green:
        raise Failed(f"no Green among {[(e['role'], e['label']) for e in every]}")
    took = s.act(click(element=green["id"]))
    s.comes("colour=Green")
    return f"opened in {opened}, chosen in {took}"


def saves(s):
    took = s.act(key("s", "ctrl"))
    s.comes("menu Save")
    return took


def leaves_greyed(s):
    why = s.refused("greyed out", click(name="Not now"))
    return why


def leaves_ours(s):
    try:
        raise Failed(f"it told of {len(s.listing('eyeline-sample')['elements'])} controls")
    except Failed as told:
        if "told of" in str(told):
            raise
        why = str(told)
    try:
        s.act(click(name="Press me", app="eyeline-sample"))
    except Failed:
        if "pressed" not in s.lines("eyeline-sample"):
            return why
    raise Failed("it was clicked")


def stays_behind(s):
    if any(line.startswith("key ") for line in s.lines()) or any(line.startswith("key ") for line in s.lines("Persons")):
        raise Failed("a key was pressed for real")
    return "no real key anywhere"


def pictures(s):
    said = []
    for what, path in {"window": "/frame?app=Sample", "screen": "/frame", "again": "/frame"}.items():
        began = time.monotonic()
        status, heads, body = s.ask(path)
        if status != 200 or body[:2] != b"\xff\xd8":
            raise Failed(f"{what}: {status} {body[:200]}")
        said.append(f"{what} {len(body)} bytes, {(time.monotonic() - began) * 1000:.0f} ms, {heads['X-Screen']}")
    return "; ".join(said)


def costs(s):
    time.sleep(8)
    idle = s.load(10)
    return f"nobody asks: {idle}"


def under_load(s):
    """The same things while every core has twice as much to do as it can."""
    work = [subprocess.Popen([sys.executable, "-c", "while True: sum(range(9999))"]) for _ in range(os.cpu_count() * 2)]
    try:
        time.sleep(1)
        said = []
        for _ in range(3):
            began = time.monotonic()
            count = len(s.listing()["elements"])
            listed = time.monotonic() - began
            tick = s.act(click(name="Tick me"))
            began = time.monotonic()
            status = s.ask("/frame")[0]
            took = time.monotonic() - began
            said.append(f"list {listed * 1000:.0f} ms ({count}), tick {tick}, picture {took * 1000:.0f} ms ({status})")
            if status != 200 or max(listed, took) > 2:
                raise Failed("; ".join(said))
            time.sleep(2.5)
        return "; ".join(said)
    finally:
        for one in work:
            one.kill()


def open_other(s):
    """A second app, behind that of the person."""
    s.start(["Other"], s.env)
    s.wait(lambda: "open" in s.lines("Other"), "the other window", 5)
    time.sleep(1)
    run("xdotool", "search", "--name", "^Persons to try", "windowactivate", "--sync")


def of(app, role, label, s):
    return next(e["id"] for e in s.listing(app)["elements"] if (e["role"], e["label"]) == (role, label))


def name_in(s, app):
    return next((line[5:] for line in reversed(s.lines(app)) if line.startswith("name=")), "")


def two_apps(s):
    """Two tasks work in two apps in turn. Each has chosen its field once, and goes on typing there."""
    open_other(s)
    for app in ["Sample", "Other"]:
        s.act(click(element=of(app, "field", "Name", s), app=app))
    before = {app: name_in(s, app) for app in ["Sample", "Other"]}
    for word in ["one ", "two ", "three "]:
        for app in ["Sample", "Other"]:
            s.act(types(app[0] + word, app=app))
    for app in ["Sample", "Other"]:
        text = "".join(app[0] + word for word in ["one ", "two ", "three "])
        s.wait(lambda: text in name_in(s, app), f"{text!r} in {app}", 2)
        other = "O" if app == "Sample" else "S"
        if other + "one" in name_in(s, app) or any(line.startswith("notes=") and "one " in line for line in s.lines(app)[-6:]):
            raise Failed(f"{app} got what was meant for the other one: {name_in(s, app)!r}")
    # The field of one of them turns into one for a password. The other one is not held up by that.
    s.act(key("h", "ctrl", app="Other"))
    s.wait(lambda: "hidden" in s.lines("Other"), "the hidden field", 2)
    held = name_in(s, "Other")
    said = s.refused("password", types("secret", app="Other"))
    s.act(types("four ", app="Sample"))
    s.wait(lambda: name_in(s, "Sample").endswith("four "), "the word after that", 2)
    if name_in(s, "Other") != held:
        raise Failed(f"typed into a password field: {name_in(s, 'Other')!r}")
    return f"three words each in turn, {before} became {name_in(s, 'Sample')!r} and {held!r}; a field that became one for a password: {said[:60]}"


def two_apps_by_hand(s):
    """The same with the real keyboard: each time the app comes forward, and its own field gets the keys."""
    # Not the field that has the keyboard of its window anyway.
    for app in ["Sample", "Other"]:
        s.act(click(element=of(app, "field", "Notes", s), app=app))
    s.act(types("real S", mode="mouse", app="Sample"), quietly=False)
    s.act(types("real O", mode="mouse", app="Other"), quietly=False)
    for app in ["Sample", "Other"]:
        text = f"real {app[0]}"
        try:
            s.wait(lambda: any(line.startswith("notes=") and text in line for line in s.lines(app)), "the text", 2)
        except Failed:
            raise Failed(f"{text!r} did not come to the chosen field of {app}: {s.lines(app)[-3:]}") from None
    return "each got its own"


def person_goes_to(window):
    """They press something for it. A window that comes forward without that is put back, as something that the agent caused."""
    run("xdotool", "key", "Escape")
    time.sleep(0.1)
    run("xdotool", "windowactivate", "--sync", window)


def the_person_goes_elsewhere(s):
    """The person clicks into another field of the first app and goes back. What the agent chose there is not valid any more."""
    for app in ["Sample", "Other"]:
        s.act(click(element=of(app, "field", "Notes", s), app=app))
    window = run("xdotool", "search", "--onlyvisible", "--name", "^Sample to try").split()[0]
    before = run("xdotool", "getactivewindow")
    # Only looking at it changes nothing.
    person_goes_to(window)
    time.sleep(0.3)
    run("xdotool", "windowactivate", "--sync", before)
    s.act(types("after a look ", app="Sample"))
    status, heads, _ = s.ask("/frame?app=Sample")
    corner = [int(n) for n in heads["X-Screen"].split(",")[:2]] if status == 200 else [0, 0]
    name = next(e for e in s.listing()["elements"] if e["label"] == "Name")
    person_goes_to(window)
    run("xdotool", "mousemove", str(corner[0] + name["x"]), str(corner[1] + name["y"]))
    run("xdotool", "click", "1")
    s.wait(lambda: next(e for e in s.listing()["elements"] if e["label"] == "Name")["focused"], "the person in the other field", 2)
    run("xdotool", "windowactivate", "--sync", before)
    time.sleep(1)
    lines = len(s.lines())
    said = [s.refused("", types("not here", app="Sample"))]
    said.append(s.refused("", types("not here", mode="mouse", app="Sample"), quietly=False))
    if any("not here" in line for line in s.lines()[lines:]):
        raise Failed(f"typed after all: {s.lines()[lines:]}")
    s.act(types("still mine ", app="Other"))
    s.wait(lambda: any("still mine" in line for line in s.lines("Other")), "the text in the other app", 2)
    s.act(click(element=of("Sample", "field", "Notes", s)))
    s.act(types("chosen again ", app="Sample"))
    s.wait(lambda: any(line.startswith("notes=") and "chosen again" in line for line in s.lines()), "the text after a new choice", 2)
    return "; ".join(said)


def the_window_goes(s):
    """The window with the chosen field is closed, and another one of the same app stays."""
    papers = [os.path.join(s.dir, name) for name in ["stays.txt", "goes.txt"]]
    before = run("xdotool", "getactivewindow")
    for paper in papers:
        with open(paper, "w", encoding="utf-8") as file:
            file.write("")
        s.children.append(subprocess.Popen(["mousepad", "--opening-mode=window", paper], env=s.env, stderr=subprocess.DEVNULL))
        time.sleep(1.5)
    run("xdotool", "windowactivate", "--sync", before)
    told = s.listing("Mousepad")
    if "goes" not in told["window"]:
        raise Failed(f"the upper window is {told['window']}")
    s.act(click(element=next(e["id"] for e in told["elements"] if e["role"] == "field"), app="Mousepad"))
    run("xdotool", "windowclose", run("xdotool", "search", "--name", "goes.txt").split()[-1])
    time.sleep(0.7)
    said = [s.refused("", types("lost", app="Mousepad")), s.refused("", types("lost", app="Mousepad", mode="mouse"), quietly=False)]
    left = next(e for e in s.listing("Mousepad")["elements"] if e["role"] == "field")
    if left["value"]:
        raise Failed(f"the other window got {left['value']!r}")
    return "; ".join(said)


def really(s):
    before = persons()
    field = s.element("field", "Password")["id"]
    into = click(element=field, mode="mouse")
    for what, then in {
        "typed": types("x", mode="mouse"),
        "typed by its number": types("x", element=field, mode="mouse"),
        "a key": key("a", mode="mouse"),
        "pasted": key("v", "ctrl", mode="mouse"),
        "deleted": key("backspace", mode="mouse"),
        "typed as it likes": types("x", element=field),
    }.items():
        try:
            s.refused("password", into, then, quietly=False)
            untouched(s)
        except Failed as why:
            raise Failed(f"{what}: {why}") from None
    pressed = s.lines().count("pressed")
    clicked = s.act(click(element=s.element("button", "Press me")["id"], mode="mouse"), quietly=False)
    s.wait(lambda: s.lines().count("pressed") == pressed + 1, "the click", 2)
    text = " \u00dfaZ9?\u20ac\u0416"
    name = s.element("field", "Name")["id"]
    typed = s.act(click(element=name), key("end", mode="mouse"), types(text, mode="mouse"), quietly=False)
    s.wait(lambda: any(line.startswith("name=") and line.endswith(text) for line in s.lines()), "the text", 2)
    s.act(key("s", "ctrl", mode="mouse"), quietly=False)
    s.wait(lambda: s.lines().count("menu Save") == 2, "the real shortcut", 2)
    time.sleep(3)
    if persons() != before:
        raise Failed(f"{before} became {persons()}")
    return f"six ways into the password refused, clicked in {clicked}, typed in {typed}, everything put back"


def frozen(s):
    """The person is in a password field, and its app does not answer. What is typed now would still arrive there."""
    window = run("xdotool", "search", "--onlyvisible", "--name", "^Sample to try").split()[0]
    pid = int(run("xdotool", "getwindowpid", window))
    before = run("xdotool", "getactivewindow")
    run("xdotool", "windowactivate", "--sync", window)
    s.act(click(element=s.element("field", "Password")["id"], mode="mouse"), quietly=False)
    s.wait(lambda: s.element("field", "Password")["focused"], "the password field with the keyboard", 2)
    said = [s.refused("password", types("x", mode="mouse"), quietly=False)]
    os.kill(pid, signal.SIGSTOP)
    try:
        for what, then in {"typed": types("x", mode="mouse"), "a key": key("a", mode="mouse"), "again": types("x", mode="mouse")}.items():
            try:
                said.append(f"{what}: {s.refused('', then, quietly=False)}")
            except Failed as why:
                raise Failed(f"{what}, while the app was frozen: {why}") from None
    finally:
        os.kill(pid, signal.SIGCONT)
        time.sleep(1)
        run("xdotool", "windowactivate", "--sync", before)
    untouched(s)
    return "; ".join(said)


def keeps_silent(s):
    """The person works in an app that tells nothing of its controls, as many terminals do."""
    before = run("xdotool", "getactivewindow")
    env = dict(os.environ, HOME=s.dir, NO_AT_BRIDGE="1")
    silent = subprocess.Popen(["mousepad", "--disable-server", os.path.join(s.dir, "silent.txt")], env=env, stderr=subprocess.DEVNULL)
    try:
        s.wait(lambda: run("xdotool", "search", "--onlyvisible", "--name", "silent.txt"), "the silent app", 5)
        window = run("xdotool", "search", "--onlyvisible", "--name", "silent.txt").split()[-1]
        run("xdotool", "windowactivate", "--sync", window)
        behind = s.act(types("quiet ", element=s.element("field", "Name")["id"]))
        said = s.refused("password", types("x", mode="mouse", app="Mousepad"), quietly=False)
        return f"typed behind it in {behind}; into it: {said}"
    finally:
        silent.kill()
        silent.wait(5)
        run("xdotool", "windowactivate", "--sync", before)


def stops(s):
    """The user says stop while something is going on. The windows say when the last of it came."""
    time.sleep(1.2)
    said = []
    name = s.element("field", "Name")["id"]
    ten = [click(element=s.element("button", "Press me")["id"], app="Sample") for _ in range(10)]
    slow = [step for one in ten for step in (one, {"type": "wait", "ms": 60})]
    cases = {
        "a list behind the person": (slow, "background", "pressed"),
        "ten real clicks": ([dict(one, mode="mouse") for one in ten], None, "pressed"),
        "a long text by the real keyboard": ([click(element=name, app="Sample"), dict(types("long text " * 80, app="Sample"), mode="mouse")], None, "key"),
        "letters that no key has": ([click(element=name, app="Sample"), dict(types("\u0928\u092e\u0938\u094d\u0924\u0947 \u0926\u0941\u0928\u093f\u092f\u093e " * 20, app="Sample"), mode="mouse")], None, "key"),
    }
    for what, (actions, mode, sign) in cases.items():
        if mode:
            actions = [dict(one, mode=mode) for one in actions]
        before = len(s.lines())
        told = []
        ask = threading.Thread(target=lambda: told.append(s.ask("/act", actions)))
        ask.start()
        begun = lambda: sum(line.startswith(sign) for line in s.lines()[before:]) >= 3
        s.wait(begun, f"the beginning of {what}", 6)
        asked = time.time()
        status = s.ask("/halt", {})[0]
        answered = time.time() - asked
        ask.join(5)
        time.sleep(0.6)
        with open(s.log("Sample") + ".times", encoding="utf-8") as file:
            last = max(float(line) for line in file)
        if status != 200 or not told or told[0][0] != 409 or "The user said stop." not in str(told[0][2]):
            raise Failed(f"{what}: {status}, {told}")
        late = (last - asked) * 1000
        said.append(f"{what}: answered after {answered * 1000:.1f} ms, the last of it {late:.0f} ms after the request")
        if late > 50:
            raise Failed("; ".join(said))
        if s.ask("/act", [key("a", app="Sample")])[0] != 409:
            raise Failed(f"{what}: it went on afterwards")
        s.ask("/halt", {"off": True})
        # The keyboard and the mouse are free: nothing is held down.
        s.act(dict(click(element=s.element("checkbox", "Tick me")["id"])), quietly=False)
        run("xdotool", "search", "--name", "^Persons to try", "windowactivate", "--sync")
        time.sleep(1.2)
    return "; ".join(said)


def waits_for_the_person(s):
    """The person moves their mouse all the time. The agent has to leave the real one alone."""
    moves = subprocess.Popen(["bash", "-c", "while true; do xdotool mousemove_relative 1 1 mousemove_relative -- -1 -1; sleep 0.1; done"])
    # For a second after its own click the agent takes only a press or more than 4 pixels for the person's hand.
    time.sleep(1.5)
    try:
        return s.refused("the owner was using", click(element=s.element("button", "Press me")["id"], mode="mouse"), quietly=False)
    finally:
        moves.terminate()


def ends_with_the_desktop(s):
    """After a log out it could not see the next desktop, and would be in the way of an engine that can."""
    told, tell = os.pipe()
    words = ["Xvfb", "-displayfd", str(tell), "-screen", "0", "640x480x24"]
    desktop = subprocess.Popen(words, pass_fds=[tell], stderr=subprocess.DEVNULL)
    port, env = s.PORT + 1, dict(s.env, DISPLAY=":" + os.read(told, 9).decode().strip())
    words = [s.engine.args[0], "--background", "--token", s.TOKEN, "--port", str(port)]
    engine = subprocess.Popen(words, env=env, stdout=s.trace, stderr=s.trace)
    s.children += [desktop, engine]
    s.wait(lambda: s.ask("/health", port=port)[0] == 200, "its engine")
    time.sleep(0.5)
    if engine.poll() is not None:
        raise Failed("it ended while the desktop was still there")
    desktop.kill()
    began = time.monotonic()
    try:
        engine.wait(5)
    except subprocess.TimeoutExpired:
        raise Failed("it is still there without its desktop") from None
    return f"after {time.monotonic() - began:.2f} s"


def starts(s):
    said = []
    paper = os.path.join(s.dir, "paper.txt")
    with open(paper, "w", encoding="utf-8") as file:
        file.write("paper")
    os.mkdir(os.path.join(s.dir, "A folder"))
    script = os.path.join(s.dir, "script")
    with open(script, "w", encoding="utf-8") as file:
        file.write("#!/bin/sh\ntouch " + os.path.join(s.dir, "ran"))
    os.chmod(script, 0o755)

    def one(what, action, quietly=True):
        before = persons()[0]
        try:
            said.append(f"{what}: {s.act(action, quietly=quietly)}")
        except Failed as why:
            raise Failed("; ".join(said + [f"{what}: {why}"])) from None
        return before

    one("text behind", {"type": "open", "path": paper, "app": "Mousepad"})
    one("app behind", {"type": "open_app", "app": "Thunar File Manager"})
    kinds = sorted({e["role"] for e in s.listing("Thunar File Manager")["elements"]})
    said.append(f"it tells of {kinds}")
    one("text in the app for texts", {"type": "open", "path": paper, "app": None})
    where = run("pgrep", "-n", "-x", "thunar")
    if where and os.readlink(f"/proc/{where}/cwd") != s.dir:
        raise Failed(f"the app began in {os.readlink(f'/proc/{where}/cwd')} and not at home")
    before = one("folder in front", {"type": "open", "path": os.path.join(s.dir, "A folder"), "front": True, "app": None}, False)
    if persons()[0] == before:
        raise Failed("the folder did not come to the front")
    said.append(s.refused("program or a script", {"type": "open", "path": script, "app": None}))
    said.append(s.refused("no app called", {"type": "open_app", "app": "No such app"}))
    return "; ".join(said)


def main(words):
    try:
        s = Stage(os.path.abspath(words[0]))
    except Failed as why:
        print("FAILED to begin:", why)
        return 2
    checks = [
        ("lists what can be used", sees), ("keeps the password to itself", keeps_the_password), ("presses a button", presses),
        ("ticks a box and sees it", ticks), ("types into a field", writes), ("types two lines", writes_lines),
        ("chooses a row", chooses), ("opens a row", opens), ("scrolls a list", scrolls),
        ("types a choice into a box", types_a_choice), ("chooses from a box that opens", chooses_from_a_box), ("runs the command of a shortcut", saves),
        ("leaves a greyed out button alone", leaves_greyed), ("leaves Eyeline's own windows alone", leaves_ours),
        ("two apps in turn", two_apps), ("presses no real key", stays_behind), ("takes pictures", pictures), ("costs", costs),
        ("ends with the desktop", ends_with_the_desktop),
    ]
    if "--busy" in words:
        checks += [("answers while the computer is at work", under_load)]
    if "--real" in words:
        checks += [("with the real mouse and keyboard", really), ("stops at once", stops), ("two apps in turn with the real keyboard", two_apps_by_hand), ("the person goes elsewhere in one of them", the_person_goes_elsewhere), ("the window goes", the_window_goes), ("types nothing while nobody can tell where it would go", frozen), ("keeps silent", keeps_silent), ("waits for the person's hands", waits_for_the_person)]
    if "--apps" in words:
        checks += [("starts and opens", starts)]
    checks += [("the password is what it was", untouched)]
    failed = 0
    for what, check in checks:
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
    if sys.argv[1:2] == ["window"]:
        window(sys.argv[2], sys.argv[3])
    else:
        sys.exit(main(sys.argv[1:]))
